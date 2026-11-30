/*
 * Laive Audio — CoreAudio AudioServerPlugIn (HAL) para macOS
 *
 * Expõe um dispositivo de entrada estéreo nativo ("Laive Audio", 48 kHz, Float32)
 * para OBS Studio, Wirecast, Logic e outras DAWs do macOS, lendo o ring buffer
 * POSIX `/laive_audio_pcm_v2` escrito pelo `laive-server`.
 *
 * Compilar no macOS: ./build-macos.sh
 * Instalar no macOS: sudo ./install-macos.sh
 */

#include <CoreAudio/AudioServerPlugIn.h>
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach_time.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

#include "../shared/laive_shm.h"

// O SDK novo não declara mais este seletor em AudioServerPlugIn.h; o valor é o 'slay' de AudioHardware.h.
#ifndef kAudioDevicePropertyStreamConfiguration
#define kAudioDevicePropertyStreamConfiguration ((AudioObjectPropertySelector)'slay')
#endif

#define kPlugIn_BundleID "com.laive.audio.driver"
#define kObjectID_PlugIn kAudioObjectPlugInObject
#define kObjectID_Device 2
#define kObjectID_Stream_Input 3

#define kDevice_SampleRate ((Float64)LAIVE_SAMPLE_RATE)
#define kDevice_Channels LAIVE_CHANNELS
#define kDevice_RingBufferFrames LAIVE_RING_FRAMES
#define kProducerBlockFrames (LAIVE_SAMPLE_RATE / 50u)

_Static_assert(sizeof(Float32) == sizeof(uint32_t), "Laive PCM ABI");
_Static_assert(offsetof(LaiveSharedAudioRing, interleaved_pcm) == 24, "Laive SHM ABI");

static pthread_mutex_t gPlugInMutex = PTHREAD_MUTEX_INITIALIZER;
static UInt32 gPlugInRefCount = 0;
static AudioServerPlugInHostRef gPlugInHost = NULL;

static _Atomic UInt32 gIOClientsRunning = 0;
static _Atomic UInt64 gAnchorHostTime = 0;
static _Atomic UInt64 gClockSeed = 0;
static Float64 gHostTicksPerFrame = 0.0;

static pthread_mutex_t gShmMutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_t gShmThread;
static _Atomic bool gShmThreadRunning = false;
static _Atomic bool gShmNeedsRefresh = true;
static const LaiveSharedAudioRing *gShmRing = NULL;
static uint32_t *gSharedReadIndex = NULL;
static uint32_t gLocalReadIndex = 0;
static bool gRingPrimed = false;
static UInt64 gCachedCycle = 0;
static UInt32 gCachedFrames = 0;
static Float32 gCachedInput[LAIVE_RING_FRAMES * LAIVE_CHANNELS];

// As funções Locked usam gShmMutex. Apenas a thread auxiliar abre e mapeia o objeto
// durante I/O; o callback de áudio usa trylock e nunca aguarda a thread auxiliar.
static void LaiveShm_CloseLocked(void) {
    if (gShmRing != NULL) {
        munmap((void *)gShmRing, sizeof(LaiveSharedAudioRing));
        gShmRing = NULL;
    }
    gRingPrimed = false;
    gCachedFrames = 0;
}

static bool LaiveShm_Compatible(const LaiveSharedAudioRing *ring) {
    return __atomic_load_n(&ring->magic, __ATOMIC_ACQUIRE) == LAIVE_SHM_MAGIC
        && __atomic_load_n(&ring->version, __ATOMIC_RELAXED) == LAIVE_SHM_VERSION
        && __atomic_load_n(&ring->sample_rate, __ATOMIC_RELAXED) == LAIVE_SAMPLE_RATE
        && __atomic_load_n(&ring->channels, __ATOMIC_RELAXED) == LAIVE_CHANNELS;
}

// O HAL possui o segmento de feedback e mantém seu nome entre reinícios do daemon.
static void LaiveShm_OpenFeedbackLocked(void) {
    if (gSharedReadIndex != NULL) {
        return;
    }
    int fd = shm_open(LAIVE_SHM_POSIX_READ_INDEX_NAME, O_RDWR | O_CREAT, 0644);
    if (fd < 0) {
        return;
    }
    struct stat metadata;
    size_t bytes = sizeof(*gSharedReadIndex);
    bool valid = fstat(fd, &metadata) == 0 && metadata.st_uid == geteuid()
        && (metadata.st_mode & 0777) == 0644;
    if (valid && (metadata.st_size == (off_t)bytes ||
                  (metadata.st_size == 0 && ftruncate(fd, (off_t)bytes) == 0))) {
        void *view = mmap(NULL, bytes, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        if (view != MAP_FAILED) {
            gSharedReadIndex = view;
        }
    }
    close(fd);
}

static void LaiveShm_RefreshLocked(void) {
    if (gShmRing != NULL) {
        if (LaiveShm_Compatible(gShmRing)) {
            return;
        }
        LaiveShm_CloseLocked();
    }
    int fd = shm_open(LAIVE_SHM_POSIX_NAME, O_RDONLY, 0);
    if (fd < 0) {
        return;
    }
    struct stat metadata;
    if (fstat(fd, &metadata) != 0 || metadata.st_size < (off_t)sizeof(LaiveSharedAudioRing)
        || (metadata.st_mode & 0777) != 0644) {
        close(fd);
        return;
    }
    LaiveSharedAudioRing *ring = mmap(NULL, sizeof(*ring), PROT_READ, MAP_SHARED, fd, 0);
    close(fd);
    if (ring == MAP_FAILED) {
        return;
    }
    if (!LaiveShm_Compatible(ring)) {
        munmap(ring, sizeof(*ring));
        return;
    }
    gShmRing = ring;
    gLocalReadIndex = __atomic_load_n(&ring->write_index, __ATOMIC_ACQUIRE);
}

static void *LaiveShm_RefreshThread(void *unused) {
    (void)unused;
    const struct timespec retry = { .tv_sec = 0, .tv_nsec = 100000000L };
    while (atomic_load(&gShmThreadRunning)) {
        if (atomic_load(&gShmNeedsRefresh) || gSharedReadIndex == NULL) {
            pthread_mutex_lock(&gShmMutex);
            LaiveShm_OpenFeedbackLocked();
            if (atomic_load(&gShmNeedsRefresh)) {
                LaiveShm_RefreshLocked();
                atomic_store(&gShmNeedsRefresh, gShmRing == NULL);
            }
            pthread_mutex_unlock(&gShmMutex);
        }
        nanosleep(&retry, NULL);
    }
    return NULL;
}

// Chamado sob gPlugInMutex. A thread auxiliar usa apenas gShmMutex.
static void LaiveShm_Stop(void) {
    if (atomic_exchange(&gShmThreadRunning, false)) {
        pthread_join(gShmThread, NULL);
    }
    pthread_mutex_lock(&gShmMutex);
    LaiveShm_CloseLocked();
    if (gSharedReadIndex != NULL) {
        munmap(gSharedReadIndex, sizeof(*gSharedReadIndex));
        gSharedReadIndex = NULL;
    }
    pthread_mutex_unlock(&gShmMutex);
}

static bool LaiveShm_FillLocked(Float32 *out, UInt32 frameCount) {
    const LaiveSharedAudioRing *ring = gShmRing;
    if (ring == NULL || !LaiveShm_Compatible(ring)) {
        atomic_store(&gShmNeedsRefresh, true);
        gRingPrimed = false;
        return false;
    }
    uint32_t write = __atomic_load_n(&ring->write_index, __ATOMIC_ACQUIRE);
    uint32_t available = write - gLocalReadIndex;
    uint32_t prefill = kProducerBlockFrames + frameCount;
    if (prefill > LAIVE_RING_FRAMES - kProducerBlockFrames) {
        prefill = LAIVE_RING_FRAMES - kProducerBlockFrames;
    }

    if (available > LAIVE_RING_FRAMES) {
        gLocalReadIndex = write;
        available = 0;
        gRingPrimed = false;
    } else if (available > LAIVE_RING_FRAMES - kProducerBlockFrames) {
        gLocalReadIndex = write - prefill;
        available = prefill;
    }
    if (available < frameCount) {
        gRingPrimed = false;
    }
    if (available >= prefill) {
        gRingPrimed = true;
    }
    if (!gRingPrimed) {
        return false;
    }

    for (UInt32 frame = 0; frame < frameCount; ++frame) {
        uint32_t slot = (gLocalReadIndex % LAIVE_RING_FRAMES) * LAIVE_CHANNELS;
        for (UInt32 channel = 0; channel < LAIVE_CHANNELS; ++channel) {
            uint32_t bits = __atomic_load_n(&ring->interleaved_pcm[slot + channel], __ATOMIC_RELAXED);
            memcpy(&out[frame * LAIVE_CHANNELS + channel], &bits, sizeof(bits));
        }
        gLocalReadIndex++;
    }
    if (gSharedReadIndex != NULL) {
        __atomic_store_n(gSharedReadIndex, gLocalReadIndex, __ATOMIC_RELEASE);
    }
    return true;
}

static void LaiveShm_ReadFrames(Float32 *out, UInt32 frames, const AudioServerPlugInIOCycleInfo *cycle) {
    if (frames == 0) {
        return;
    }
    size_t bytes = (size_t)frames * LAIVE_CHANNELS * sizeof(Float32);
    if (frames > LAIVE_RING_FRAMES - kProducerBlockFrames || pthread_mutex_trylock(&gShmMutex) != 0) {
        memset(out, 0, bytes);
        return;
    }

    // Clientes que leem o mesmo ciclo ouvem o mesmo PCM e avançam o anel uma só vez.
    if (cycle != NULL && frames == gCachedFrames && cycle->mIOCycleCounter == gCachedCycle) {
        memcpy(out, gCachedInput, bytes);
    } else {
        if (!LaiveShm_FillLocked(out, frames)) {
            memset(out, 0, bytes);
        }
        if (cycle != NULL) {
            gCachedFrames = frames;
            gCachedCycle = cycle->mIOCycleCounter;
            memcpy(gCachedInput, out, bytes);
        }
    }
    pthread_mutex_unlock(&gShmMutex);
}

static void UpdateHostTicksPerFrame(void) {
    struct mach_timebase_info tb;
    mach_timebase_info(&tb);
    Float64 nanosPerTick = (Float64)tb.numer / (Float64)tb.denom;
    gHostTicksPerFrame = (1000000000.0 / kDevice_SampleRate) / nanosPerTick;
}

// ───────────────────── COM / IUnknown ─────────────────────

static HRESULT Laive_QueryInterface(void *inDriver, REFIID inUUID, LPVOID *outInterface) {
    CFUUIDRef requested = CFUUIDCreateFromUUIDBytes(NULL, inUUID);
    Boolean match = CFEqual(requested, IUnknownUUID) ||
                    CFEqual(requested, kAudioServerPlugInDriverInterfaceUUID);
    CFRelease(requested);
    if (!match) {
        *outInterface = NULL;
        return E_NOINTERFACE;
    }
    pthread_mutex_lock(&gPlugInMutex);
    gPlugInRefCount++;
    pthread_mutex_unlock(&gPlugInMutex);
    *outInterface = inDriver;
    return S_OK;
}

static ULONG Laive_AddRef(void *inDriver) {
    (void)inDriver;
    pthread_mutex_lock(&gPlugInMutex);
    UInt32 count = ++gPlugInRefCount;
    pthread_mutex_unlock(&gPlugInMutex);
    return count;
}

static ULONG Laive_Release(void *inDriver) {
    (void)inDriver;
    pthread_mutex_lock(&gPlugInMutex);
    UInt32 count = (gPlugInRefCount > 0) ? --gPlugInRefCount : 0;
    if (count == 0) {
        LaiveShm_Stop();
    }
    pthread_mutex_unlock(&gPlugInMutex);
    return count;
}

// ───────────────────── Plug-in lifecycle ─────────────────────

static OSStatus Laive_Initialize(AudioServerPlugInDriverRef inDriver, AudioServerPlugInHostRef inHost) {
    (void)inDriver;
    gPlugInHost = inHost;
    UpdateHostTicksPerFrame();
    return noErr;
}

static OSStatus Laive_CreateDevice(AudioServerPlugInDriverRef inDriver, CFDictionaryRef inDescription,
                                   const AudioServerPlugInClientInfo *inClientInfo, AudioObjectID *outDeviceObjectID) {
    (void)inDriver; (void)inDescription; (void)inClientInfo; (void)outDeviceObjectID;
    return kAudioHardwareUnsupportedOperationError;
}

static OSStatus Laive_DestroyDevice(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID) {
    (void)inDriver; (void)inDeviceObjectID;
    return kAudioHardwareUnsupportedOperationError;
}

static OSStatus Laive_AddDeviceClient(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                      const AudioServerPlugInClientInfo *inClientInfo) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientInfo;
    return noErr;
}

static OSStatus Laive_RemoveDeviceClient(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                         const AudioServerPlugInClientInfo *inClientInfo) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientInfo;
    return noErr;
}

static OSStatus Laive_PerformDeviceConfigurationChange(AudioServerPlugInDriverRef inDriver,
                                                       AudioObjectID inDeviceObjectID,
                                                       UInt64 inChangeAction, void *inChangeInfo) {
    (void)inDriver; (void)inDeviceObjectID; (void)inChangeAction; (void)inChangeInfo;
    return noErr;
}

static OSStatus Laive_AbortDeviceConfigurationChange(AudioServerPlugInDriverRef inDriver,
                                                     AudioObjectID inDeviceObjectID,
                                                     UInt64 inChangeAction, void *inChangeInfo) {
    (void)inDriver; (void)inDeviceObjectID; (void)inChangeAction; (void)inChangeInfo;
    return noErr;
}

// ───────────────────── Properties ─────────────────────

static Boolean Laive_HasProperty(AudioServerPlugInDriverRef inDriver, AudioObjectID inObjectID,
                                 pid_t inClientProcessID, const AudioObjectPropertyAddress *inAddress) {
    (void)inDriver; (void)inClientProcessID;
    if (inObjectID == kObjectID_PlugIn) {
        switch (inAddress->mSelector) {
            case kAudioObjectPropertyBaseClass:
            case kAudioObjectPropertyClass:
            case kAudioObjectPropertyOwner:
            case kAudioObjectPropertyManufacturer:
            case kAudioObjectPropertyOwnedObjects:
            case kAudioPlugInPropertyDeviceList:
            case kAudioPlugInPropertyTranslateUIDToDevice:
            case kAudioPlugInPropertyResourceBundle:
                return true;
            default:
                return false;
        }
    }
    if (inObjectID == kObjectID_Device) {
        switch (inAddress->mSelector) {
            case kAudioObjectPropertyBaseClass:
            case kAudioObjectPropertyClass:
            case kAudioObjectPropertyOwner:
            case kAudioObjectPropertyName:
            case kAudioObjectPropertyManufacturer:
            case kAudioObjectPropertyOwnedObjects:
            case kAudioDevicePropertyDeviceUID:
            case kAudioDevicePropertyModelUID:
            case kAudioDevicePropertyTransportType:
            case kAudioDevicePropertyRelatedDevices:
            case kAudioDevicePropertyClockDomain:
            case kAudioDevicePropertyDeviceIsAlive:
            case kAudioDevicePropertyDeviceIsRunning:
            case kAudioDevicePropertyDeviceCanBeDefaultDevice:
            case kAudioDevicePropertyDeviceCanBeDefaultSystemDevice:
            case kAudioDevicePropertyLatency:
            case kAudioDevicePropertyStreams:
            case kAudioObjectPropertyControlList:
            case kAudioDevicePropertySafetyOffset:
            case kAudioDevicePropertyNominalSampleRate:
            case kAudioDevicePropertyAvailableNominalSampleRates:
            case kAudioDevicePropertyIsHidden:
            case kAudioDevicePropertyZeroTimeStampPeriod:
            case kAudioDevicePropertyStreamConfiguration:
                return true;
            default:
                return false;
        }
    }
    if (inObjectID == kObjectID_Stream_Input) {
        switch (inAddress->mSelector) {
            case kAudioObjectPropertyBaseClass:
            case kAudioObjectPropertyClass:
            case kAudioObjectPropertyOwner:
            case kAudioStreamPropertyIsActive:
            case kAudioStreamPropertyDirection:
            case kAudioStreamPropertyTerminalType:
            case kAudioStreamPropertyStartingChannel:
            case kAudioStreamPropertyLatency:
            case kAudioStreamPropertyVirtualFormat:
            case kAudioStreamPropertyPhysicalFormat:
            case kAudioStreamPropertyAvailableVirtualFormats:
            case kAudioStreamPropertyAvailablePhysicalFormats:
                return true;
            default:
                return false;
        }
    }
    return false;
}

static OSStatus Laive_IsPropertySettable(AudioServerPlugInDriverRef inDriver, AudioObjectID inObjectID,
                                         pid_t inClientProcessID, const AudioObjectPropertyAddress *inAddress,
                                         Boolean *outIsSettable) {
    (void)inDriver; (void)inObjectID; (void)inClientProcessID; (void)inAddress;
    *outIsSettable = false;
    return noErr;
}

static AudioStreamBasicDescription MakeStreamFormat(void) {
    AudioStreamBasicDescription fmt;
    memset(&fmt, 0, sizeof(fmt));
    fmt.mSampleRate = kDevice_SampleRate;
    fmt.mFormatID = kAudioFormatLinearPCM;
    fmt.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
    fmt.mBytesPerPacket = kDevice_Channels * sizeof(Float32);
    fmt.mFramesPerPacket = 1;
    fmt.mBytesPerFrame = kDevice_Channels * sizeof(Float32);
    fmt.mChannelsPerFrame = kDevice_Channels;
    fmt.mBitsPerChannel = 32;
    return fmt;
}

static OSStatus Laive_GetPropertyDataSize(AudioServerPlugInDriverRef inDriver, AudioObjectID inObjectID,
                                          pid_t inClientProcessID, const AudioObjectPropertyAddress *inAddress,
                                          UInt32 inQualifierDataSize, const void *inQualifierData, UInt32 *outDataSize) {
    (void)inDriver; (void)inClientProcessID; (void)inQualifierDataSize; (void)inQualifierData;
    switch (inAddress->mSelector) {
        case kAudioObjectPropertyBaseClass:
        case kAudioObjectPropertyClass:
            *outDataSize = sizeof(AudioClassID);
            return noErr;
        case kAudioObjectPropertyOwner:
            *outDataSize = sizeof(AudioObjectID);
            return noErr;
        case kAudioObjectPropertyName:
        case kAudioObjectPropertyManufacturer:
        case kAudioPlugInPropertyResourceBundle:
        case kAudioDevicePropertyDeviceUID:
        case kAudioDevicePropertyModelUID:
            *outDataSize = sizeof(CFStringRef);
            return noErr;
        case kAudioObjectPropertyOwnedObjects:
        case kAudioPlugInPropertyDeviceList:
        case kAudioDevicePropertyRelatedDevices:
            *outDataSize = sizeof(AudioObjectID);
            return noErr;
        case kAudioDevicePropertyStreams:
            if (inAddress->mScope == kAudioObjectPropertyScopeOutput) {
                *outDataSize = 0;
            } else {
                *outDataSize = sizeof(AudioObjectID);
            }
            return noErr;
        case kAudioObjectPropertyControlList:
            *outDataSize = 0;
            return noErr;
        case kAudioPlugInPropertyTranslateUIDToDevice:
            *outDataSize = sizeof(AudioObjectID);
            return noErr;
        case kAudioDevicePropertyTransportType:
        case kAudioDevicePropertyClockDomain:
        case kAudioDevicePropertyDeviceIsAlive:
        case kAudioDevicePropertyDeviceIsRunning:
        case kAudioDevicePropertyDeviceCanBeDefaultDevice:
        case kAudioDevicePropertyDeviceCanBeDefaultSystemDevice:
        case kAudioDevicePropertyLatency:
        case kAudioDevicePropertySafetyOffset:
        case kAudioDevicePropertyIsHidden:
        case kAudioDevicePropertyZeroTimeStampPeriod:
        case kAudioStreamPropertyIsActive:
        case kAudioStreamPropertyDirection:
        case kAudioStreamPropertyTerminalType:
        case kAudioStreamPropertyStartingChannel:
            *outDataSize = sizeof(UInt32);
            return noErr;
        case kAudioDevicePropertyNominalSampleRate:
            *outDataSize = sizeof(Float64);
            return noErr;
        case kAudioDevicePropertyAvailableNominalSampleRates:
            *outDataSize = sizeof(AudioValueRange);
            return noErr;
        case kAudioDevicePropertyStreamConfiguration:
            if (inAddress->mScope == kAudioObjectPropertyScopeInput) {
                *outDataSize = sizeof(AudioBufferList);
            } else {
                *outDataSize = offsetof(AudioBufferList, mBuffers);
            }
            return noErr;
        case kAudioStreamPropertyVirtualFormat:
        case kAudioStreamPropertyPhysicalFormat:
            *outDataSize = sizeof(AudioStreamBasicDescription);
            return noErr;
        case kAudioStreamPropertyAvailableVirtualFormats:
        case kAudioStreamPropertyAvailablePhysicalFormats:
            *outDataSize = sizeof(AudioStreamRangedDescription);
            return noErr;
        default:
            return kAudioHardwareUnknownPropertyError;
    }
}

static OSStatus Laive_GetPropertyData(AudioServerPlugInDriverRef inDriver, AudioObjectID inObjectID,
                                      pid_t inClientProcessID, const AudioObjectPropertyAddress *inAddress,
                                      UInt32 inQualifierDataSize, const void *inQualifierData,
                                      UInt32 inDataSize, UInt32 *outDataSize, void *outData) {
    (void)inDriver; (void)inClientProcessID; (void)inQualifierDataSize; (void)inDataSize;
    switch (inAddress->mSelector) {
        case kAudioObjectPropertyBaseClass:
            *(AudioClassID *)outData = kAudioObjectClassID;
            *outDataSize = sizeof(AudioClassID);
            return noErr;
        case kAudioObjectPropertyClass:
            if (inObjectID == kObjectID_PlugIn) *(AudioClassID *)outData = kAudioPlugInClassID;
            else if (inObjectID == kObjectID_Device) *(AudioClassID *)outData = kAudioDeviceClassID;
            else *(AudioClassID *)outData = kAudioStreamClassID;
            *outDataSize = sizeof(AudioClassID);
            return noErr;
        case kAudioObjectPropertyOwner:
            *(AudioObjectID *)outData = (inObjectID == kObjectID_Stream_Input) ? kObjectID_Device : kAudioObjectUnknown;
            *outDataSize = sizeof(AudioObjectID);
            return noErr;
        case kAudioObjectPropertyName:
            *(CFStringRef *)outData = CFSTR("Laive Audio");
            *outDataSize = sizeof(CFStringRef);
            return noErr;
        case kAudioObjectPropertyManufacturer:
            *(CFStringRef *)outData = CFSTR("Laive Audio");
            *outDataSize = sizeof(CFStringRef);
            return noErr;
        case kAudioPlugInPropertyResourceBundle:
            *(CFStringRef *)outData = CFSTR("");
            *outDataSize = sizeof(CFStringRef);
            return noErr;
        case kAudioDevicePropertyDeviceUID:
            *(CFStringRef *)outData = CFSTR("LaiveAudioDevice_UID");
            *outDataSize = sizeof(CFStringRef);
            return noErr;
        case kAudioDevicePropertyModelUID:
            *(CFStringRef *)outData = CFSTR("LaiveAudioDevice_ModelUID");
            *outDataSize = sizeof(CFStringRef);
            return noErr;
        case kAudioObjectPropertyOwnedObjects:
            *(AudioObjectID *)outData = (inObjectID == kObjectID_PlugIn) ? kObjectID_Device : kObjectID_Stream_Input;
            *outDataSize = sizeof(AudioObjectID);
            return noErr;
        case kAudioPlugInPropertyDeviceList:
        case kAudioDevicePropertyRelatedDevices:
            *(AudioObjectID *)outData = kObjectID_Device;
            *outDataSize = sizeof(AudioObjectID);
            return noErr;
        case kAudioPlugInPropertyTranslateUIDToDevice: {
            CFStringRef uid = *(CFStringRef *)inQualifierData;
            *(AudioObjectID *)outData = CFEqual(uid, CFSTR("LaiveAudioDevice_UID")) ? kObjectID_Device : kAudioObjectUnknown;
            *outDataSize = sizeof(AudioObjectID);
            return noErr;
        }
        case kAudioDevicePropertyStreams:
            if (inAddress->mScope == kAudioObjectPropertyScopeOutput) {
                *outDataSize = 0;
            } else {
                *(AudioObjectID *)outData = kObjectID_Stream_Input;
                *outDataSize = sizeof(AudioObjectID);
            }
            return noErr;
        case kAudioObjectPropertyControlList:
            *outDataSize = 0;
            return noErr;
        case kAudioDevicePropertyTransportType:
            *(UInt32 *)outData = kAudioDeviceTransportTypeVirtual;
            *outDataSize = sizeof(UInt32);
            return noErr;
        case kAudioDevicePropertyClockDomain:
        case kAudioDevicePropertyLatency:
        case kAudioDevicePropertySafetyOffset:
        case kAudioDevicePropertyIsHidden:
            *(UInt32 *)outData = 0;
            *outDataSize = sizeof(UInt32);
            return noErr;
        case kAudioDevicePropertyDeviceIsAlive:
        case kAudioDevicePropertyDeviceCanBeDefaultDevice:
        case kAudioDevicePropertyDeviceCanBeDefaultSystemDevice:
        case kAudioStreamPropertyIsActive:
        case kAudioStreamPropertyDirection: /* 1 = input */
        case kAudioStreamPropertyStartingChannel:
            *(UInt32 *)outData = 1;
            *outDataSize = sizeof(UInt32);
            return noErr;
        case kAudioDevicePropertyDeviceIsRunning:
            *(UInt32 *)outData = (gIOClientsRunning > 0) ? 1 : 0;
            *outDataSize = sizeof(UInt32);
            return noErr;
        case kAudioDevicePropertyZeroTimeStampPeriod:
            *(UInt32 *)outData = kDevice_RingBufferFrames;
            *outDataSize = sizeof(UInt32);
            return noErr;
        case kAudioDevicePropertyNominalSampleRate:
            *(Float64 *)outData = kDevice_SampleRate;
            *outDataSize = sizeof(Float64);
            return noErr;
        case kAudioDevicePropertyAvailableNominalSampleRates: {
            AudioValueRange *r = (AudioValueRange *)outData;
            r->mMinimum = kDevice_SampleRate;
            r->mMaximum = kDevice_SampleRate;
            *outDataSize = sizeof(AudioValueRange);
            return noErr;
        }
        case kAudioDevicePropertyStreamConfiguration: {
            AudioBufferList *abl = (AudioBufferList *)outData;
            if (inAddress->mScope == kAudioObjectPropertyScopeInput) {
                abl->mNumberBuffers = 1;
                abl->mBuffers[0].mNumberChannels = kDevice_Channels;
                abl->mBuffers[0].mDataByteSize = 0;
                abl->mBuffers[0].mData = NULL;
                *outDataSize = sizeof(AudioBufferList);
            } else {
                abl->mNumberBuffers = 0;
                *outDataSize = offsetof(AudioBufferList, mBuffers);
            }
            return noErr;
        }
        case kAudioStreamPropertyTerminalType:
            *(UInt32 *)outData = kAudioStreamTerminalTypeLine;
            *outDataSize = sizeof(UInt32);
            return noErr;
        case kAudioStreamPropertyVirtualFormat:
        case kAudioStreamPropertyPhysicalFormat:
            *(AudioStreamBasicDescription *)outData = MakeStreamFormat();
            *outDataSize = sizeof(AudioStreamBasicDescription);
            return noErr;
        case kAudioStreamPropertyAvailableVirtualFormats:
        case kAudioStreamPropertyAvailablePhysicalFormats: {
            AudioStreamRangedDescription *rd = (AudioStreamRangedDescription *)outData;
            rd->mFormat = MakeStreamFormat();
            rd->mSampleRateRange.mMinimum = kDevice_SampleRate;
            rd->mSampleRateRange.mMaximum = kDevice_SampleRate;
            *outDataSize = sizeof(AudioStreamRangedDescription);
            return noErr;
        }
        default:
            return kAudioHardwareUnknownPropertyError;
    }
}

static OSStatus Laive_SetPropertyData(AudioServerPlugInDriverRef inDriver, AudioObjectID inObjectID,
                                      pid_t inClientProcessID, const AudioObjectPropertyAddress *inAddress,
                                      UInt32 inQualifierDataSize, const void *inQualifierData,
                                      UInt32 inDataSize, const void *inData) {
    (void)inDriver; (void)inObjectID; (void)inClientProcessID; (void)inAddress;
    (void)inQualifierDataSize; (void)inQualifierData; (void)inDataSize; (void)inData;
    return kAudioHardwareUnsupportedOperationError;
}

// ───────────────────── IO ─────────────────────

static OSStatus Laive_StartIO(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientID;
    pthread_mutex_lock(&gPlugInMutex);
    if (gIOClientsRunning == 0) {
        atomic_store(&gAnchorHostTime, mach_absolute_time());
        atomic_fetch_add(&gClockSeed, 1);
        atomic_store(&gShmNeedsRefresh, true);
        atomic_store(&gShmThreadRunning, true);
        if (pthread_create(&gShmThread, NULL, LaiveShm_RefreshThread, NULL) != 0) {
            atomic_store(&gShmThreadRunning, false);
            pthread_mutex_unlock(&gPlugInMutex);
            return kAudioHardwareUnspecifiedError;
        }
    }
    gIOClientsRunning++;
    pthread_mutex_unlock(&gPlugInMutex);
    return noErr;
}

static OSStatus Laive_StopIO(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientID;
    pthread_mutex_lock(&gPlugInMutex);
    if (gIOClientsRunning > 0 && --gIOClientsRunning == 0) {
        LaiveShm_Stop();
    }
    pthread_mutex_unlock(&gPlugInMutex);
    return noErr;
}

static OSStatus Laive_GetZeroTimeStamp(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                       UInt32 inClientID, Float64 *outSampleTime, UInt64 *outHostTime, UInt64 *outSeed) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientID;
    UInt64 anchor = atomic_load(&gAnchorHostTime);
    UInt64 now = mach_absolute_time();
    Float64 ticksPerCycle = gHostTicksPerFrame * (Float64)kDevice_RingBufferFrames;
    UInt64 cycles = (UInt64)((Float64)(now - anchor) / ticksPerCycle);
    *outSampleTime = (Float64)(cycles * kDevice_RingBufferFrames);
    *outHostTime = anchor + (UInt64)((Float64)cycles * ticksPerCycle);
    *outSeed = atomic_load(&gClockSeed);
    return noErr;
}

static OSStatus Laive_WillDoIOOperation(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                        UInt32 inClientID, UInt32 inOperationID, Boolean *outWillDo, Boolean *outWillDoInPlace) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientID;
    *outWillDo = (inOperationID == kAudioServerPlugInIOOperationReadInput);
    *outWillDoInPlace = true;
    return noErr;
}

static OSStatus Laive_BeginIOOperation(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                       UInt32 inClientID, UInt32 inOperationID, UInt32 inIOBufferFrameSize,
                                       const AudioServerPlugInIOCycleInfo *inIOCycleInfo) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientID; (void)inOperationID;
    (void)inIOBufferFrameSize; (void)inIOCycleInfo;
    return noErr;
}

static OSStatus Laive_DoIOOperation(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                    AudioObjectID inStreamObjectID, UInt32 inClientID, UInt32 inOperationID,
                                    UInt32 inIOBufferFrameSize, const AudioServerPlugInIOCycleInfo *inIOCycleInfo,
                                    void *ioMainBuffer, void *ioSecondaryBuffer) {
    (void)inDriver; (void)inDeviceObjectID; (void)inStreamObjectID; (void)inClientID;
    (void)ioSecondaryBuffer;
    if (inOperationID == kAudioServerPlugInIOOperationReadInput && ioMainBuffer != NULL) {
        LaiveShm_ReadFrames((Float32 *)ioMainBuffer, inIOBufferFrameSize, inIOCycleInfo);
    }
    return noErr;
}

static OSStatus Laive_EndIOOperation(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                     UInt32 inClientID, UInt32 inOperationID, UInt32 inIOBufferFrameSize,
                                     const AudioServerPlugInIOCycleInfo *inIOCycleInfo) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientID; (void)inOperationID;
    (void)inIOBufferFrameSize; (void)inIOCycleInfo;
    return noErr;
}

static AudioServerPlugInDriverInterface gDriverInterface = {
    NULL,
    Laive_QueryInterface,
    Laive_AddRef,
    Laive_Release,
    Laive_Initialize,
    Laive_CreateDevice,
    Laive_DestroyDevice,
    Laive_AddDeviceClient,
    Laive_RemoveDeviceClient,
    Laive_PerformDeviceConfigurationChange,
    Laive_AbortDeviceConfigurationChange,
    Laive_HasProperty,
    Laive_IsPropertySettable,
    Laive_GetPropertyDataSize,
    Laive_GetPropertyData,
    Laive_SetPropertyData,
    Laive_StartIO,
    Laive_StopIO,
    Laive_GetZeroTimeStamp,
    Laive_WillDoIOOperation,
    Laive_BeginIOOperation,
    Laive_DoIOOperation,
    Laive_EndIOOperation,
};

static AudioServerPlugInDriverInterface *gDriverInterfacePtr = &gDriverInterface;

void *LaiveAudio_Create(CFAllocatorRef inAllocator, CFUUIDRef inRequestedTypeUUID) {
    (void)inAllocator;
    if (!CFEqual(inRequestedTypeUUID, kAudioServerPlugInTypeUUID)) {
        return NULL;
    }
    pthread_mutex_lock(&gPlugInMutex);
    gPlugInRefCount++;
    pthread_mutex_unlock(&gPlugInMutex);
    return &gDriverInterfacePtr;
}
