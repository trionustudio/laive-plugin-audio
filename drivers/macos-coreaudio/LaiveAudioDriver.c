/*
 * Laive Audio — CoreAudio AudioServerPlugIn (HAL) para macOS
 *
 * Expõe um dispositivo de entrada estéreo nativo ("Laive Audio", 48 kHz, Float32)
 * para OBS Studio, vMix/Wirecast, Logic e qualquer DAW do macOS, lendo o ring buffer
 * POSIX `/laive_audio_v1` escrito pelo `laive-server`.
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
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

#include "../shared/laive_shm.h"

#define kPlugIn_BundleID "com.laive.audio.driver"
#define kObjectID_PlugIn kAudioObjectPlugInObject
#define kObjectID_Device 2
#define kObjectID_Stream_Input 3

#define kDevice_SampleRate 48000.0
#define kDevice_Channels 2
#define kDevice_RingBufferFrames 4096

static pthread_mutex_t gPlugInMutex = PTHREAD_MUTEX_INITIALIZER;
static UInt32 gPlugInRefCount = 0;
static AudioServerPlugInHostRef gPlugInHost = NULL;

static Float64 gSampleRate = kDevice_SampleRate;
static UInt32 gIOClientsRunning = 0;
static UInt64 gAnchorHostTime = 0;
static Float64 gHostTicksPerFrame = 0.0;

static int gShmFd = -1;
static LaiveSharedAudioRing *gShmRing = NULL;
static uint32_t gLocalReadIndex = 0;

static void LaiveShm_Close(void) {
    if (gShmRing != NULL && gShmRing != MAP_FAILED) {
        munmap(gShmRing, sizeof(LaiveSharedAudioRing));
    }
    gShmRing = NULL;
    if (gShmFd >= 0) {
        close(gShmFd);
        gShmFd = -1;
    }
}

static Boolean LaiveShm_EnsureOpen(void) {
    if (gShmRing != NULL) {
        if (gShmRing->magic == LAIVE_SHM_MAGIC && gShmRing->version == LAIVE_SHM_VERSION) {
            return true;
        }
        LaiveShm_Close();
    }
    int fd = shm_open("/laive_audio_v1", O_RDWR, 0666);
    if (fd < 0) {
        return false;
    }
    void *ptr = mmap(NULL, sizeof(LaiveSharedAudioRing), PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (ptr == MAP_FAILED) {
        close(fd);
        return false;
    }
    LaiveSharedAudioRing *ring = (LaiveSharedAudioRing *)ptr;
    if (ring->magic != LAIVE_SHM_MAGIC || ring->version != LAIVE_SHM_VERSION) {
        munmap(ptr, sizeof(LaiveSharedAudioRing));
        close(fd);
        return false;
    }
    gShmFd = fd;
    gShmRing = ring;
    uint32_t w = __atomic_load_n(&ring->write_index, __ATOMIC_ACQUIRE);
    gLocalReadIndex = (w > 512) ? (w - 512) : 0;
    __atomic_store_n(&ring->read_index, gLocalReadIndex, __ATOMIC_RELEASE);
    return true;
}

static void LaiveShm_ReadFrames(Float32 *outInterleaved, UInt32 frameCount) {
    if (!LaiveShm_EnsureOpen()) {
        memset(outInterleaved, 0, frameCount * kDevice_Channels * sizeof(Float32));
        return;
    }
    uint32_t w = __atomic_load_n(&gShmRing->write_index, __ATOMIC_ACQUIRE);
    uint32_t avail = w - gLocalReadIndex;

    // Se o escritor deu a volta no anel, salta para uma posição segura atrás do write_index.
    if (avail > LAIVE_RING_FRAMES - frameCount) {
        gLocalReadIndex = w - (frameCount * 2);
        avail = w - gLocalReadIndex;
    }

    if (avail < frameCount) {
        memset(outInterleaved, 0, frameCount * kDevice_Channels * sizeof(Float32));
        return;
    }

    for (UInt32 f = 0; f < frameCount; ++f) {
        uint32_t slot = (gLocalReadIndex % LAIVE_RING_FRAMES) * LAIVE_CHANNELS;
        outInterleaved[f * 2] = gShmRing->interleaved_pcm[slot];
        outInterleaved[f * 2 + 1] = gShmRing->interleaved_pcm[slot + 1];
        gLocalReadIndex++;
    }
    __atomic_store_n(&gShmRing->read_index, gLocalReadIndex, __ATOMIC_RELEASE);
}

static void UpdateHostTicksPerFrame(void) {
    struct mach_timebase_info tb;
    mach_timebase_info(&tb);
    Float64 nanosPerTick = (Float64)tb.numer / (Float64)tb.denom;
    gHostTicksPerFrame = (1000000000.0 / gSampleRate) / nanosPerTick;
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
        LaiveShm_Close();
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
    fmt.mSampleRate = gSampleRate;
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
        case kAudioStreamPropertyLatency:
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
        case kAudioStreamPropertyLatency:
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
            *(Float64 *)outData = gSampleRate;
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
        gAnchorHostTime = mach_absolute_time();
        LaiveShm_EnsureOpen();
    }
    gIOClientsRunning++;
    pthread_mutex_unlock(&gPlugInMutex);
    return noErr;
}

static OSStatus Laive_StopIO(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID, UInt32 inClientID) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientID;
    pthread_mutex_lock(&gPlugInMutex);
    if (gIOClientsRunning > 0) {
        gIOClientsRunning--;
    }
    pthread_mutex_unlock(&gPlugInMutex);
    return noErr;
}

static OSStatus Laive_GetZeroTimeStamp(AudioServerPlugInDriverRef inDriver, AudioObjectID inDeviceObjectID,
                                       UInt32 inClientID, Float64 *outSampleTime, UInt64 *outHostTime, UInt64 *outSeed) {
    (void)inDriver; (void)inDeviceObjectID; (void)inClientID;
    UInt64 now = mach_absolute_time();
    Float64 ticksPerCycle = gHostTicksPerFrame * (Float64)kDevice_RingBufferFrames;
    UInt64 cycles = (UInt64)((Float64)(now - gAnchorHostTime) / ticksPerCycle);
    *outSampleTime = (Float64)(cycles * kDevice_RingBufferFrames);
    *outHostTime = gAnchorHostTime + (UInt64)((Float64)cycles * ticksPerCycle);
    *outSeed = 1;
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
    (void)inIOCycleInfo; (void)ioSecondaryBuffer;
    if (inOperationID == kAudioServerPlugInIOOperationReadInput && ioMainBuffer != NULL) {
        LaiveShm_ReadFrames((Float32 *)ioMainBuffer, inIOBufferFrameSize);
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
