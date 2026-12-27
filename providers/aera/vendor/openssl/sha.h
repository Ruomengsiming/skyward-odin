#pragma once
/* Minimal OpenSSL-compatible SHA-256 one-shot interface. */

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SHA256_DIGEST_LENGTH 32

void SHA256(const unsigned char *data, size_t len,
            unsigned char out[SHA256_DIGEST_LENGTH]);

#ifdef __cplusplus
}
#endif
