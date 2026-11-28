/*
 * pvm C ABI — one engine, JSON in, JSON out.
 *
 *   PvmEngine *engine = pvm_engine_new("/home/me/.local/share/pvm", NULL);
 *   char *reply = pvm_call(engine, "{\"op\":\"list_accounts\"}");
 *   printf("%s\n", reply);
 *   pvm_free_string(reply);
 *   pvm_engine_free(engine);
 *
 * Requests:  {"op": "...", ...named arguments...}
 * Replies:   {"ok": true,  "data": ...}
 *            {"ok": false, "error": {"kind": "...", "message": "..."}}
 *
 * Every reply is a heap string owned by the caller; free it with
 * pvm_free_string. pvm_call never returns NULL.
 */
#ifndef PVM_H
#define PVM_H

#ifdef __cplusplus
extern "C" {
#endif

typedef struct PvmEngine PvmEngine;

/* Contract version of the request/response JSON. */
const char *pvm_abi_version(void);

/* Version of the linked pvm engine. */
const char *pvm_version(void);

/*
 * Create an engine.
 *
 * base_dir:       where vault.pvm and accounts/ live; NULL uses the platform
 *                 data directory ($XDG_DATA_HOME/pvm).
 * explicit_vault: a single vault path; NULL enables account profiles.
 *
 * Returns NULL only if an argument is not valid UTF-8.
 */
PvmEngine *pvm_engine_new(const char *base_dir, const char *explicit_vault);

/* Destroy an engine. NULL is allowed. */
void pvm_engine_free(PvmEngine *engine);

/* Handle one request. The reply must be freed with pvm_free_string. */
char *pvm_call(PvmEngine *engine, const char *request_json);

/* Release a reply. NULL is allowed. */
void pvm_free_string(char *value);

#ifdef __cplusplus
}
#endif

#endif /* PVM_H */
