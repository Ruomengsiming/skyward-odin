#pragma once
/* property_get/property_set shim over bionic. Avoids linking libcutils. */

#include <string.h>
#include <sys/system_properties.h>

#ifndef PROPERTY_VALUE_MAX
#define PROPERTY_VALUE_MAX PROP_VALUE_MAX
#endif

#ifdef __cplusplus
extern "C" {
#endif

static inline int property_get(const char *name, char *value, const char *def) {
  const int length = __system_property_get(name, value);
  if (length > 0) return length;
  if (def != nullptr) {
    const size_t n = strlen(def);
    if (n < PROPERTY_VALUE_MAX) {
      memcpy(value, def, n + 1);
      return (int)n;
    }
    return 0;
  }
  if (value != nullptr) value[0] = '\0';
  return 0;
}

static inline int property_set(const char *name, const char *value) {
  return __system_property_set(name, value);
}

#ifdef __cplusplus
}
#endif
