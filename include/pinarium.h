#ifndef PINARIUM_H
#define PINARIUM_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct pn_session pn_session;
enum { PN_OK = 0, PN_HALTED = 1, PN_RESET_REQUESTED = 2, PN_ERROR = -1 };

uint32_t pn_abi_version(void);
/* A session and its returned error pointer are local to the creating thread.
 * Calls are serialized by the host. Destroy a session after a panic error. */
pn_session *pn_create(const char *circuit_json);
void pn_destroy(pn_session *session);
/* Borrowed until the next operation on the session; NULL session selects create error. */
const char *pn_last_error(const pn_session *session);
int32_t pn_load_rom(pn_session *session, const uint8_t *data, size_t size);
int32_t pn_write_flash(pn_session *session, size_t offset, const uint8_t *data, size_t size);
int32_t pn_boot(pn_session *session);
/* Executes a bounded scheduling-step budget; call again to resume. */
int32_t pn_run(pn_session *session, uint64_t budget);
int32_t pn_set_parameter(pn_session *session, const char *id, const char *key, const char *json_value);
int32_t pn_snapshot(pn_session *session, char **out_json);
int32_t pn_take_uart(pn_session *session, uint8_t **out_data, size_t *out_size);
void pn_free_string(char *value);
void pn_free_bytes(uint8_t *data, size_t size);

#ifdef __cplusplus
}
#endif
#endif
