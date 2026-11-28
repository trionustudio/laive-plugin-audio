#ifndef LAIVE_SHM_H
#define LAIVE_SHM_H

#include <stdint.h>

#define LAIVE_SHM_MAGIC 0x4C415645u /* "LAVE" */
#define LAIVE_SHM_VERSION 1u
#define LAIVE_RING_FRAMES 4096u
#define LAIVE_CHANNELS 2u

/*
 * Contrato de memória compartilhada (Lock-Free Ring Buffer) entre o motor Rust (laive-server)
 * e os drivers virtuais nativos:
 * - macOS: CoreAudio AudioServerPlugIn (HAL) -> /tmp/laive_audio_shm ou POSIX shm_open("/laive_audio_v1")
 * - Windows: ASIO COM DLL (LaiveAudioASIO)   -> Local\LaiveAudioShmV1
 *
 * O consumidor (driver) DEVE publicar `read_index` depois de cada bloco lido e, se o escritor der a
 * volta no anel (write_index - posição própria + bloco > LAIVE_RING_FRAMES), pular para uma posição
 * segura. O Laive Bridge usa o `read_index` para casar o ritmo de escrita com o relógio do driver.
 */
typedef struct {
    uint32_t magic;
    uint32_t version;
    uint32_t sample_rate;
    uint32_t channels;
    volatile uint32_t write_index;
    volatile uint32_t read_index;
    float interleaved_pcm[LAIVE_RING_FRAMES * LAIVE_CHANNELS];
} LaiveSharedAudioRing;

#endif /* LAIVE_SHM_H */
