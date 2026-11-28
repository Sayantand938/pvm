#define _POSIX_C_SOURCE 200809L

/*
 * Smoke test for the pvm C ABI: create an account, store an entry, read it
 * back, change the master password and confirm a wrong password is rejected.
 *
 * Build and run with smoke/run.sh.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "pvm.h"

static int failures = 0;

static void check(int condition, const char *what, const char *reply) {
    if (condition) {
        printf("ok   %s\n", what);
    } else {
        printf("FAIL %s\n     reply: %s\n", what, reply ? reply : "(null)");
        failures += 1;
    }
}

/* Send one request and return a malloc'd copy of the reply. */
static char *send(PvmEngine *engine, const char *request) {
    char *reply = pvm_call(engine, request);
    char *copy = strdup(reply ? reply : "");
    pvm_free_string(reply);
    return copy;
}

static int has(const char *haystack, const char *needle) {
    return haystack != NULL && strstr(haystack, needle) != NULL;
}

/* Copy the string value of a camelCase field out of a JSON reply. */
static void field(const char *json, const char *key, char *out, size_t size) {
    out[0] = '\0';
    char needle[64];
    snprintf(needle, sizeof needle, "\"%s\":\"", key);
    const char *start = strstr(json, needle);
    if (start == NULL) {
        return;
    }
    start += strlen(needle);
    size_t index = 0;
    while (start[index] != '\0' && start[index] != '"' && index + 1 < size) {
        out[index] = start[index];
        index += 1;
    }
    out[index] = '\0';
}

int main(void) {
    char base[] = "/tmp/pvm-c-smoke-XXXXXX";
    if (mkdtemp(base) == NULL) {
        perror("mkdtemp");
        return 1;
    }
    setenv("PVM_TEST_FAST_KDF", "1", 1);

    printf("abi  %s\n", pvm_abi_version());
    printf("pvm  %s\n", pvm_version());

    PvmEngine *engine = pvm_engine_new(base, NULL);
    if (engine == NULL) {
        fprintf(stderr, "pvm_engine_new returned NULL\n");
        return 1;
    }

    char *reply = send(engine, "{\"op\":\"list_accounts\"}");
    check(has(reply, "\"ok\":true"), "empty account list", reply);
    free(reply);

    reply = send(engine,
                 "{\"op\":\"create_account\",\"identifier\":\"ada@example.com\","
                 "\"password\":\"correct horse battery staple\"}");
    check(has(reply, "\"ok\":true"), "create account", reply);
    check(has(reply, "ada@example.com"), "account echoed", reply);
    char account[64];
    field(reply, "accountId", account, sizeof account);
    check(account[0] != '\0', "account id returned", reply);
    free(reply);

    reply = send(engine,
                 "{\"op\":\"save_entry\",\"entry\":{\"name\":\"github\","
                 "\"username\":\"octocat\",\"password\":\"hunter2\","
                 "\"url\":\"https://github.com\"}}");
    check(has(reply, "\"ok\":true"), "save entry", reply);
    free(reply);

    reply = send(engine, "{\"op\":\"list_entries\"}");
    check(has(reply, "\"name\":\"github\""), "entry listed", reply);
    check(has(reply, "\"hasPassword\":true"), "list hides the password", reply);
    check(!has(reply, "hunter2"), "list never leaks the secret", reply);
    free(reply);

    reply = send(engine, "{\"op\":\"get_entry\",\"name\":\"GitHub\"}");
    check(has(reply, "\"password\":\"hunter2\""), "entry read by prefix", reply);
    free(reply);

    reply = send(engine,
                 "{\"op\":\"generate_password\",\"options\":{\"length\":20,"
                 "\"symbols\":true,\"avoidAmbiguous\":false}}");
    check(has(reply, "\"ok\":true"), "generate password", reply);
    free(reply);

    reply = send(engine,
                 "{\"op\":\"change_master_password\",\"current\":\"correct horse battery staple\","
                 "\"new\":\"a brand new passphrase\"}");
    check(has(reply, "\"ok\":true"), "change master password", reply);
    free(reply);

    reply = send(engine, "{\"op\":\"lock\"}");
    check(has(reply, "\"ok\":true"), "lock", reply);
    free(reply);

    char request[512];
    snprintf(request, sizeof request,
             "{\"op\":\"unlock\",\"accountId\":\"%s\","
             "\"password\":\"correct horse battery staple\"}", account);
    reply = send(engine, request);
    check(has(reply, "\"kind\":\"auth\""), "old password rejected", reply);
    free(reply);

    snprintf(request, sizeof request,
             "{\"op\":\"unlock\",\"accountId\":\"%s\","
             "\"password\":\"a brand new passphrase\"}", account);
    reply = send(engine, request);
    check(has(reply, "\"ok\":true"), "new password accepted", reply);
    free(reply);

    reply = send(engine, "{\"op\":\"nonsense\"}");
    check(has(reply, "\"kind\":\"usage\""), "unknown op is a usage error", reply);
    free(reply);

    pvm_engine_free(engine);

    char command[256];
    snprintf(command, sizeof command, "rm -rf '%s'", base);
    if (system(command) != 0) {
        fprintf(stderr, "warning: could not remove %s\n", base);
    }

    if (failures == 0) {
        printf("\nC smoke test passed\n");
        return 0;
    }
    printf("\n%i check(s) failed\n", failures);
    return 1;
}
