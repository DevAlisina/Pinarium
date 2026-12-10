#ifndef PINARIUM_H
#define PINARIUM_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct pn_session pn_session;
enum { PN_OK = 0, PN_HALTED = 1, PN_RESET_REQUESTED = 2, PN_DEBUG_PAUSED = 3, PN_ERROR = -1 };

uint32_t pn_abi_version(void);
/* A session and its returned error pointer are local to the creating thread.
 * Calls are serialized by the host. Destroy a session after a panic error. */
pn_session *pn_create(const char *circuit_json);
/* Synchronous model callback on the creating thread. Write NUL-terminated UTF-8 JSON
 * to response (capacity includes NUL). Return 0 on success. Do not call Pinarium
 * session operations from a callback. Context ownership transfers on entry; release
 * is invoked once at destruction or creation failure. */
typedef int32_t (*pn_model_callback)(void *context, const char *request, char *response, size_t capacity);
typedef void (*pn_model_release)(void *context);
pn_session *pn_create_host(const char *circuit_json, const char *definitions_json, pn_model_callback callback, void *context, pn_model_release release);
void pn_destroy(pn_session *session);
/* Borrowed until the next operation on the session; NULL session selects create error. */
const char *pn_last_error(const pn_session *session);
int32_t pn_load_rom(pn_session *session, const uint8_t *data, size_t size);
int32_t pn_write_flash(pn_session *session, size_t offset, const uint8_t *data, size_t size);
int32_t pn_boot(pn_session *session);
/* Executes a positive scheduling-step budget. PN_OK permits another run;
 * PN_DEBUG_PAUSED requires pn_resume, and PN_RESET_REQUESTED requires pn_reset. */
int32_t pn_run(pn_session *session, uint64_t budget);
int32_t pn_set_parameter(pn_session *session, const char *id, const char *key, const char *json_value);
int32_t pn_snapshot(pn_session *session, char **out_json);
int32_t pn_take_uart(pn_session *session, uint8_t **out_data, size_t *out_size);
int32_t pn_pause(pn_session *session);
int32_t pn_resume(pn_session *session);
int32_t pn_stop(pn_session *session);
int32_t pn_reset(pn_session *session, uint32_t *cause);
int32_t pn_clock(pn_session *session, uint64_t *cycle, uint64_t *hz);
int32_t pn_capabilities(pn_session *session, char **out_json);
/* Drain the bounded event queue. Free returned JSON with pn_free_string. */
int32_t pn_take_events(pn_session *session, char **out_json);
/* Send bytes to a controller; accepted is the number queued. */
int32_t pn_send_uart(pn_session *session, uint32_t port, const uint8_t *data, size_t size, size_t *accepted);
/* Interleaved signed 16-bit stereo PCM; count and accepted are stereo frames. */
int32_t pn_push_pcm(pn_session *session, uint32_t port, const int16_t *data, size_t frames, size_t *accepted);
/* Snapshot of the captured mono PCM tail, signed 16-bit little endian.
 * size is in bytes; total_frames includes discarded samples. */
int32_t pn_audio_snapshot(pn_session *session, uint8_t **out_data, size_t *size, uint32_t *rate, uint64_t *total_frames);
/* Debug request and result JSON; release result with pn_free_string. */
int32_t pn_debug(pn_session *session, const char *request_json, char **out_json);
/* Virtual radio request; optional firmware ELF for BLE initialization. */
int32_t pn_network(pn_session *session, const char *request_json, const uint8_t *data, size_t size, char **out_json);
/* Release successful JSON outputs and byte buffers using their original size. */
void pn_free_string(char *value);
void pn_free_bytes(uint8_t *data, size_t size);

#ifdef __cplusplus
}
#endif
#endif
