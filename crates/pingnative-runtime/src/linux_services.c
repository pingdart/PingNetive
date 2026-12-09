#define _POSIX_C_SOURCE 200809L
#include <arpa/inet.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/videodev2.h>
#include <netdb.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/types.h>
#include <unistd.h>

static char *pn_strdup(const char *s) {
    if (!s) return NULL;
    size_t n = strlen(s);
    char *p = (char *)malloc(n + 1);
    if (p) memcpy(p, s, n + 1);
    return p;
}

static void pn_set_err(char **err_out, const char *msg) {
    if (err_out) {
        *err_out = pn_strdup(msg ? msg : "Unknown Linux native error");
    }
}

void pn_linux_free_str(char *ptr) {
    free(ptr);
}

void pn_linux_free_bytes(uint8_t *ptr) {
    free(ptr);
}

/* ---------------- Secret Service (libsecret-1.so.0 via dlopen) ---------------- */

typedef struct {
    const char *name;
    int32_t type;
} PnSecretAttribute;

typedef struct {
    const char *name;
    int32_t flags;
    PnSecretAttribute attributes[32];
    int32_t reserved;
    void *reserved1;
    void *reserved2;
    void *reserved3;
    void *reserved4;
    void *reserved5;
    void *reserved6;
    void *reserved7;
} PnSecretSchema;

typedef struct {
    uint32_t domain;
    int32_t code;
    char *message;
} PnGError;

static const PnSecretSchema *pn_secret_schema(void) {
    static const PnSecretSchema schema = {
        "dev.pingnative.vault",
        0, /* SECRET_SCHEMA_NONE */
        {
            {"service", 0}, /* SECRET_SCHEMA_ATTRIBUTE_STRING */
            {"account", 0},
            {NULL, 0}
        },
        0,
        NULL,
        NULL,
        NULL,
        NULL,
        NULL,
        NULL,
        NULL
    };
    return &schema;
}

typedef int (*FnSecretStore)(const PnSecretSchema *, const char *, const char *, const char *, void *, PnGError **, ...);
typedef char *(*FnSecretLookup)(const PnSecretSchema *, void *, PnGError **, ...);
typedef int (*FnSecretClear)(const PnSecretSchema *, void *, PnGError **, ...);
typedef void (*FnSecretFree)(char *);
typedef void (*FnGErrorFree)(PnGError *);

typedef struct {
    int attempted;
    int available;
    void *lib;
    FnSecretStore store_sync;
    FnSecretLookup lookup_sync;
    FnSecretClear clear_sync;
    FnSecretFree password_free;
    FnGErrorFree g_error_free;
    const char *collection;
} PnLibSecret;

static PnLibSecret g_secret = {0};
static pthread_mutex_t g_secret_mu = PTHREAD_MUTEX_INITIALIZER;

static int pn_ensure_libsecret_locked(char **err_out) {
    if (!g_secret.attempted) {
        g_secret.attempted = 1;
        g_secret.collection = "default";
        void *lib = dlopen("libsecret-1.so.0", RTLD_LAZY | RTLD_LOCAL);
        if (lib) {
            g_secret.lib = lib;
            *(void **)&g_secret.store_sync = dlsym(lib, "secret_password_store_sync");
            *(void **)&g_secret.lookup_sync = dlsym(lib, "secret_password_lookup_sync");
            *(void **)&g_secret.clear_sync = dlsym(lib, "secret_password_clear_sync");
            *(void **)&g_secret.password_free = dlsym(lib, "secret_password_free");
            *(void **)&g_secret.g_error_free = dlsym(lib, "g_error_free");
            if (g_secret.store_sync && g_secret.lookup_sync && g_secret.clear_sync && g_secret.password_free) {
                g_secret.available = 1;
            }
        }
    }
    if (!g_secret.available) {
        pn_set_err(err_out, "UNAVAILABLE: Secret Service (libsecret-1.so.0 / D-Bus keyring) unavailable; refusing plaintext fallback");
        return -1;
    }
    return 0;
}

int32_t pn_linux_secret_set(const char *service, const char *account, const char *secret_utf8, char **err_out) {
    if (!service || !account || !service[0] || !account[0]) {
        pn_set_err(err_out, "INVALID_ARGUMENT: Secret Service key must not be empty");
        return -1;
    }
    pthread_mutex_lock(&g_secret_mu);
    if (pn_ensure_libsecret_locked(err_out) != 0) {
        pthread_mutex_unlock(&g_secret_mu);
        return -1;
    }

    PnGError *gerr = NULL;
    char label[256];
    snprintf(label, sizeof(label), "PingNative (%s)", account);
    int ok = g_secret.store_sync(
        pn_secret_schema(),
        g_secret.collection,
        label,
        secret_utf8 ? secret_utf8 : "",
        NULL,
        &gerr,
        "service", service,
        "account", account,
        NULL
    );
    if (!ok || gerr != NULL) {
        char buf[512];
        snprintf(buf, sizeof(buf), "HARDWARE_ERROR: Secret Service store failed (%s)",
                 (gerr && gerr->message) ? gerr->message : "keyring unavailable");
        pn_set_err(err_out, buf);
        if (gerr && g_secret.g_error_free) g_secret.g_error_free(gerr);
        pthread_mutex_unlock(&g_secret_mu);
        return -1;
    }
    pthread_mutex_unlock(&g_secret_mu);
    return 0;
}

char *pn_linux_secret_get(const char *service, const char *account, int32_t *out_found, char **err_out) {
    if (out_found) *out_found = 0;
    if (!service || !account || !service[0] || !account[0]) {
        pn_set_err(err_out, "INVALID_ARGUMENT: Secret Service key must not be empty");
        return NULL;
    }
    pthread_mutex_lock(&g_secret_mu);
    if (pn_ensure_libsecret_locked(err_out) != 0) {
        pthread_mutex_unlock(&g_secret_mu);
        return NULL;
    }

    PnGError *gerr = NULL;
    char *val = g_secret.lookup_sync(
        pn_secret_schema(),
        NULL,
        &gerr,
        "service", service,
        "account", account,
        NULL
    );
    if (gerr != NULL) {
        char buf[512];
        snprintf(buf, sizeof(buf), "HARDWARE_ERROR: Secret Service lookup failed (%s)",
                 gerr->message ? gerr->message : "keyring error");
        pn_set_err(err_out, buf);
        if (g_secret.g_error_free) g_secret.g_error_free(gerr);
        if (val) g_secret.password_free(val);
        pthread_mutex_unlock(&g_secret_mu);
        return NULL;
    }
    if (!val) {
        pthread_mutex_unlock(&g_secret_mu);
        return NULL;
    }
    if (out_found) *out_found = 1;
    char *dup = pn_strdup(val);
    g_secret.password_free(val);
    pthread_mutex_unlock(&g_secret_mu);
    return dup;
}

int32_t pn_linux_secret_remove(const char *service, const char *account, char **err_out) {
    if (!service || !account || !service[0] || !account[0]) return 0;
    pthread_mutex_lock(&g_secret_mu);
    if (pn_ensure_libsecret_locked(err_out) != 0) {
        pthread_mutex_unlock(&g_secret_mu);
        return -1;
    }

    PnGError *gerr = NULL;
    g_secret.clear_sync(
        pn_secret_schema(),
        NULL,
        &gerr,
        "service", service,
        "account", account,
        NULL
    );
    if (gerr != NULL) {
        char buf[512];
        snprintf(buf, sizeof(buf), "HARDWARE_ERROR: Secret Service clear failed (%s)",
                 gerr->message ? gerr->message : "keyring error");
        pn_set_err(err_out, buf);
        if (g_secret.g_error_free) g_secret.g_error_free(gerr);
        pthread_mutex_unlock(&g_secret_mu);
        return -1;
    }
    pthread_mutex_unlock(&g_secret_mu);
    return 0;
}

int32_t pn_linux_secret_clear_service(const char *service, char **err_out) {
    if (!service || !service[0]) return 0;
    pthread_mutex_lock(&g_secret_mu);
    if (pn_ensure_libsecret_locked(err_out) != 0) {
        pthread_mutex_unlock(&g_secret_mu);
        return -1;
    }

    PnGError *gerr = NULL;
    g_secret.clear_sync(
        pn_secret_schema(),
        NULL,
        &gerr,
        "service", service,
        NULL
    );
    if (gerr != NULL) {
        char buf[512];
        snprintf(buf, sizeof(buf), "HARDWARE_ERROR: Secret Service vault clear failed (%s)",
                 gerr->message ? gerr->message : "keyring error");
        pn_set_err(err_out, buf);
        if (g_secret.g_error_free) g_secret.g_error_free(gerr);
        pthread_mutex_unlock(&g_secret_mu);
        return -1;
    }
    pthread_mutex_unlock(&g_secret_mu);
    return 0;
}

/* ---------------- OpenSSL HTTPS Fetch (libssl.so.3 / libssl.so.1.1 via dlopen) ---------------- */

typedef void *(*FnTlsClientMethod)(void);
typedef void *(*FnSslCtxNew)(void *);
typedef void (*FnSslCtxFree)(void *);
typedef int (*FnSslCtxSetDefaultVerify)(void *);
typedef void (*FnSslCtxSetVerify)(void *, int, void *);
typedef void *(*FnSslNew)(void *);
typedef void (*FnSslFree)(void *);
typedef int (*FnSslSetFd)(void *, int);
typedef long (*FnSslCtrl)(void *, int, long, void *);
typedef int (*FnSslSet1Host)(void *, const char *);
typedef int (*FnSslConnect)(void *);
typedef int (*FnSslWrite)(void *, const void *, int);
typedef int (*FnSslRead)(void *, void *, int);
typedef int (*FnSslShutdown)(void *);
typedef long (*FnSslGetVerifyResult)(void *);

typedef struct {
    int attempted;
    int available;
    void *libssl;
    FnTlsClientMethod tls_client_method;
    FnSslCtxNew ctx_new;
    FnSslCtxFree ctx_free;
    FnSslCtxSetDefaultVerify set_default_verify;
    FnSslCtxSetVerify set_verify;
    FnSslNew ssl_new;
    FnSslFree ssl_free;
    FnSslSetFd set_fd;
    FnSslCtrl ctrl;
    FnSslSet1Host set1_host;
    FnSslConnect connect;
    FnSslWrite write;
    FnSslRead read;
    FnSslShutdown shutdown;
    FnSslGetVerifyResult get_verify_result;
} PnOpenSsl;

static PnOpenSsl g_ssl = {0};
static pthread_mutex_t g_ssl_mu = PTHREAD_MUTEX_INITIALIZER;

static int pn_ensure_openssl(char **err_out) {
    pthread_mutex_lock(&g_ssl_mu);
    if (!g_ssl.attempted) {
        g_ssl.attempted = 1;
        void *lib = dlopen("libssl.so.3", RTLD_LAZY | RTLD_LOCAL);
        if (!lib) lib = dlopen("libssl.so.1.1", RTLD_LAZY | RTLD_LOCAL);
        if (lib) {
            g_ssl.libssl = lib;
            *(void **)&g_ssl.tls_client_method = dlsym(lib, "TLS_client_method");
            *(void **)&g_ssl.ctx_new = dlsym(lib, "SSL_CTX_new");
            *(void **)&g_ssl.ctx_free = dlsym(lib, "SSL_CTX_free");
            *(void **)&g_ssl.set_default_verify = dlsym(lib, "SSL_CTX_set_default_verify_paths");
            *(void **)&g_ssl.set_verify = dlsym(lib, "SSL_CTX_set_verify");
            *(void **)&g_ssl.ssl_new = dlsym(lib, "SSL_new");
            *(void **)&g_ssl.ssl_free = dlsym(lib, "SSL_free");
            *(void **)&g_ssl.set_fd = dlsym(lib, "SSL_set_fd");
            *(void **)&g_ssl.ctrl = dlsym(lib, "SSL_ctrl");
            *(void **)&g_ssl.set1_host = dlsym(lib, "SSL_set1_host");
            *(void **)&g_ssl.connect = dlsym(lib, "SSL_connect");
            *(void **)&g_ssl.write = dlsym(lib, "SSL_write");
            *(void **)&g_ssl.read = dlsym(lib, "SSL_read");
            *(void **)&g_ssl.shutdown = dlsym(lib, "SSL_shutdown");
            *(void **)&g_ssl.get_verify_result = dlsym(lib, "SSL_get_verify_result");
            if (g_ssl.tls_client_method && g_ssl.ctx_new && g_ssl.ctx_free &&
                g_ssl.set_default_verify && g_ssl.set_verify &&
                g_ssl.ssl_new && g_ssl.ssl_free && g_ssl.set_fd &&
                g_ssl.connect && g_ssl.write && g_ssl.read) {
                g_ssl.available = 1;
            }
        }
    }
    int avail = g_ssl.available;
    pthread_mutex_unlock(&g_ssl_mu);
    if (!avail) {
        pn_set_err(err_out, "UNAVAILABLE: OpenSSL (libssl.so.3 / libssl.so.1.1) not installed for HTTPS TLS");
        return -1;
    }
    return 0;
}

typedef struct {
    int fd;
    void *ctx;
    void *ssl;
} PnTlsStream;

void *pn_linux_tls_connect(const char *host, uint16_t port, uint64_t timeout_ms, char **err_out) {
    if (!host || !host[0]) {
        pn_set_err(err_out, "INVALID_ARGUMENT: Missing TLS host");
        return NULL;
    }
    if (pn_ensure_openssl(err_out) != 0) return NULL;
    char port_str[16];
    snprintf(port_str, sizeof(port_str), "%u", (unsigned)port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_family = AF_UNSPEC;
    struct addrinfo *res = NULL;
    int gai = getaddrinfo(host, port_str, &hints, &res);
    if (gai != 0 || !res) {
        pn_set_err(err_out, "HARDWARE_ERROR: TLS DNS lookup failed");
        return NULL;
    }
    int fd = -1;
    for (struct addrinfo *it = res; it; it = it->ai_next) {
        fd = socket(it->ai_family, it->ai_socktype, it->ai_protocol);
        if (fd < 0) continue;
        struct timeval tv;
        uint64_t t = timeout_ms < 100 ? 100 : timeout_ms;
        tv.tv_sec = (time_t)(t / 1000);
        tv.tv_usec = (suseconds_t)((t % 1000) * 1000);
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
        if (connect(fd, it->ai_addr, it->ai_addrlen) == 0) break;
        close(fd);
        fd = -1;
    }
    freeaddrinfo(res);
    if (fd < 0) {
        pn_set_err(err_out, "TIMEOUT: TLS TCP connect failed");
        return NULL;
    }
    void *ctx = g_ssl.ctx_new(g_ssl.tls_client_method());
    if (!ctx || g_ssl.set_default_verify(ctx) != 1) {
        if (ctx) g_ssl.ctx_free(ctx);
        close(fd);
        pn_set_err(err_out, "HARDWARE_ERROR: Failed initializing TLS context");
        return NULL;
    }
    g_ssl.set_verify(ctx, 1, NULL);
    void *ssl = g_ssl.ssl_new(ctx);
    if (!ssl) {
        g_ssl.ctx_free(ctx);
        close(fd);
        return NULL;
    }
    g_ssl.set_fd(ssl, fd);
    if (g_ssl.ctrl) g_ssl.ctrl(ssl, 55, 0, (void *)host);
    if (g_ssl.set1_host && g_ssl.set1_host(ssl, host) != 1) {
        g_ssl.ssl_free(ssl);
        g_ssl.ctx_free(ctx);
        close(fd);
        pn_set_err(err_out, "HARDWARE_ERROR: TLS hostname verify setup failed");
        return NULL;
    }
    if (g_ssl.connect(ssl) != 1) {
        g_ssl.ssl_free(ssl);
        g_ssl.ctx_free(ctx);
        close(fd);
        pn_set_err(err_out, "HARDWARE_ERROR: TLS handshake/certificate validation failed");
        return NULL;
    }
    PnTlsStream *st = (PnTlsStream *)malloc(sizeof(PnTlsStream));
    if (!st) {
        g_ssl.ssl_free(ssl);
        g_ssl.ctx_free(ctx);
        close(fd);
        return NULL;
    }
    st->fd = fd;
    st->ctx = ctx;
    st->ssl = ssl;
    return st;
}

int32_t pn_linux_tls_write(void *handle, const uint8_t *buf, size_t len) {
    PnTlsStream *st = (PnTlsStream *)handle;
    if (!st || !st->ssl) return -1;
    size_t sent = 0;
    while (sent < len) {
        int chunk = (int)((len - sent) > 16384 ? 16384 : (len - sent));
        int n = g_ssl.write(st->ssl, buf + sent, chunk);
        if (n <= 0) return -1;
        sent += (size_t)n;
    }
    return (int32_t)sent;
}

int32_t pn_linux_tls_read(void *handle, uint8_t *buf, size_t len) {
    PnTlsStream *st = (PnTlsStream *)handle;
    if (!st || !st->ssl) return -1;
    int r = g_ssl.read(st->ssl, buf, (int)len);
    if (r < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) return -2;
    return r;
}

void pn_linux_tls_close(void *handle) {
    PnTlsStream *st = (PnTlsStream *)handle;
    if (!st) return;
    if (st->ssl) {
        if (g_ssl.shutdown) g_ssl.shutdown(st->ssl);
        g_ssl.ssl_free(st->ssl);
    }
    if (st->ctx) g_ssl.ctx_free(st->ctx);
    if (st->fd >= 0) close(st->fd);
    free(st);
}

uint8_t *pn_linux_https_exchange(
    const char *host,
    uint16_t port,
    const char *raw_req,
    size_t raw_req_len,
    uint64_t timeout_ms,
    size_t *out_len,
    char **err_out
) {
    if (out_len) *out_len = 0;
    if (!host || !host[0] || !raw_req) {
        pn_set_err(err_out, "INVALID_ARGUMENT: Missing host or HTTP request");
        return NULL;
    }
    if (pn_ensure_openssl(err_out) != 0) return NULL;

    char port_str[16];
    snprintf(port_str, sizeof(port_str), "%u", (unsigned)port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_family = AF_UNSPEC;

    struct addrinfo *res = NULL;
    int gai = getaddrinfo(host, port_str, &hints, &res);
    if (gai != 0 || !res) {
        char buf[256];
        snprintf(buf, sizeof(buf), "HARDWARE_ERROR: DNS lookup failed for %s: %s", host, gai_strerror(gai));
        pn_set_err(err_out, buf);
        return NULL;
    }

    int fd = -1;
    for (struct addrinfo *it = res; it; it = it->ai_next) {
        fd = socket(it->ai_family, it->ai_socktype, it->ai_protocol);
        if (fd < 0) continue;
        struct timeval tv;
        uint64_t t = timeout_ms < 100 ? 100 : timeout_ms;
        tv.tv_sec = (time_t)(t / 1000);
        tv.tv_usec = (suseconds_t)((t % 1000) * 1000);
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
        if (connect(fd, it->ai_addr, it->ai_addrlen) == 0) {
            break;
        }
        close(fd);
        fd = -1;
    }
    freeaddrinfo(res);
    if (fd < 0) {
        char buf[256];
        snprintf(buf, sizeof(buf), "TIMEOUT: Failed connecting to %s:%u (%s)", host, (unsigned)port, strerror(errno));
        pn_set_err(err_out, buf);
        return NULL;
    }

    void *ctx = g_ssl.ctx_new(g_ssl.tls_client_method());
    if (!ctx) {
        close(fd);
        pn_set_err(err_out, "HARDWARE_ERROR: Failed creating OpenSSL SSL_CTX");
        return NULL;
    }
    if (g_ssl.set_default_verify(ctx) != 1) {
        g_ssl.ctx_free(ctx);
        close(fd);
        pn_set_err(err_out, "HARDWARE_ERROR: Failed loading system CA trust store");
        return NULL;
    }
    /* SSL_VERIFY_PEER = 1 (strict certificate verification, never disabled). */
    g_ssl.set_verify(ctx, 1, NULL);

    void *ssl = g_ssl.ssl_new(ctx);
    if (!ssl) {
        g_ssl.ctx_free(ctx);
        close(fd);
        pn_set_err(err_out, "HARDWARE_ERROR: Failed creating OpenSSL SSL handle");
        return NULL;
    }
    g_ssl.set_fd(ssl, fd);
    /* SSL_CTRL_SET_TLSEXT_HOSTNAME = 55 */
    if (g_ssl.ctrl) {
        g_ssl.ctrl(ssl, 55, 0, (void *)host);
    }
    if (g_ssl.set1_host && g_ssl.set1_host(ssl, host) != 1) {
        g_ssl.ssl_free(ssl);
        g_ssl.ctx_free(ctx);
        close(fd);
        pn_set_err(err_out, "HARDWARE_ERROR: Failed setting TLS hostname verification");
        return NULL;
    }

    if (g_ssl.connect(ssl) != 1) {
        long vr = g_ssl.get_verify_result ? g_ssl.get_verify_result(ssl) : -1;
        char buf[256];
        snprintf(buf, sizeof(buf), "HARDWARE_ERROR: TLS handshake/certificate validation failed for %s (verify=%ld)", host, vr);
        pn_set_err(err_out, buf);
        g_ssl.ssl_free(ssl);
        g_ssl.ctx_free(ctx);
        close(fd);
        return NULL;
    }

    size_t sent = 0;
    while (sent < raw_req_len) {
        int chunk = (int)((raw_req_len - sent) > 16384 ? 16384 : (raw_req_len - sent));
        int n = g_ssl.write(ssl, raw_req + sent, chunk);
        if (n <= 0) {
            pn_set_err(err_out, "HARDWARE_ERROR: TLS write failed");
            g_ssl.ssl_free(ssl);
            g_ssl.ctx_free(ctx);
            close(fd);
            return NULL;
        }
        sent += (size_t)n;
    }

    size_t cap = 8192;
    size_t len = 0;
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (!buf) {
        g_ssl.ssl_free(ssl);
        g_ssl.ctx_free(ctx);
        close(fd);
        pn_set_err(err_out, "HARDWARE_ERROR: Out of memory reading TLS response");
        return NULL;
    }

    for (;;) {
        if (len + 4096 > cap) {
            size_t next_cap = cap * 2;
            uint8_t *nb = (uint8_t *)realloc(buf, next_cap);
            if (!nb) {
                free(buf);
                g_ssl.ssl_free(ssl);
                g_ssl.ctx_free(ctx);
                close(fd);
                pn_set_err(err_out, "HARDWARE_ERROR: Out of memory expanding TLS buffer");
                return NULL;
            }
            buf = nb;
            cap = next_cap;
        }
        int r = g_ssl.read(ssl, buf + len, 4096);
        if (r > 0) {
            len += (size_t)r;
        } else if (r == 0) {
            break;
        } else {
            if (len > 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) {
                break;
            }
            if (errno == EAGAIN || errno == EWOULDBLOCK) {
                pn_set_err(err_out, "TIMEOUT: TLS read timed out");
            } else {
                pn_set_err(err_out, "HARDWARE_ERROR: TLS read failed");
            }
            free(buf);
            g_ssl.ssl_free(ssl);
            g_ssl.ctx_free(ctx);
            close(fd);
            return NULL;
        }
    }

    if (g_ssl.shutdown) g_ssl.shutdown(ssl);
    g_ssl.ssl_free(ssl);
    g_ssl.ctx_free(ctx);
    close(fd);
    if (out_len) *out_len = len;
    return buf;
}

/* ---------------- D-Bus Notifications (libdbus-1.so.3 via dlopen) ---------------- */

typedef struct {
    void *dummy1;
    void *dummy2;
    uint32_t dummy3;
    int32_t dummy4;
    int32_t dummy5;
    int32_t dummy6;
    int32_t dummy7;
    int32_t dummy8;
    int32_t dummy9;
    int32_t dummy10;
    int32_t dummy11;
    int32_t pad1;
    void *pad2;
    void *pad3;
} PnDBusMessageIter;

typedef struct {
    char *name;
    char *message;
    void *dummy[4];
} PnDBusError;

typedef void (*FnDbusErrorInit)(PnDBusError *);
typedef void (*FnDbusErrorFree)(PnDBusError *);
typedef int (*FnDbusErrorIsSet)(const PnDBusError *);
typedef void *(*FnDbusBusGet)(int, PnDBusError *);
typedef void *(*FnDbusMsgNewCall)(const char *, const char *, const char *, const char *);
typedef void (*FnDbusMsgUnref)(void *);
typedef void *(*FnDbusConnSendBlock)(void *, void *, int, PnDBusError *);
typedef void (*FnDbusIterInitAppend)(void *, PnDBusMessageIter *);
typedef int (*FnDbusIterAppendBasic)(PnDBusMessageIter *, int, const void *);
typedef int (*FnDbusIterOpenContainer)(PnDBusMessageIter *, int, const char *, PnDBusMessageIter *);
typedef int (*FnDbusIterCloseContainer)(PnDBusMessageIter *, PnDBusMessageIter *);

int32_t pn_linux_notify_dbus(const char *app_name, const char *summary, const char *body, char **err_out) {
    void *lib = dlopen("libdbus-1.so.3", RTLD_LAZY | RTLD_LOCAL);
    if (!lib) {
        pn_set_err(err_out, "UNAVAILABLE: libdbus-1.so.3 not installed for desktop notifications");
        return -1;
    }
    FnDbusErrorInit err_init = NULL;
    FnDbusErrorFree err_free = NULL;
    FnDbusErrorIsSet err_is_set = NULL;
    FnDbusBusGet bus_get = NULL;
    FnDbusMsgNewCall msg_new = NULL;
    FnDbusMsgUnref msg_unref = NULL;
    FnDbusConnSendBlock send_block = NULL;
    FnDbusIterInitAppend iter_init = NULL;
    FnDbusIterAppendBasic iter_basic = NULL;
    FnDbusIterOpenContainer iter_open = NULL;
    FnDbusIterCloseContainer iter_close = NULL;

    *(void **)&err_init = dlsym(lib, "dbus_error_init");
    *(void **)&err_free = dlsym(lib, "dbus_error_free");
    *(void **)&err_is_set = dlsym(lib, "dbus_error_is_set");
    *(void **)&bus_get = dlsym(lib, "dbus_bus_get");
    *(void **)&msg_new = dlsym(lib, "dbus_message_new_method_call");
    *(void **)&msg_unref = dlsym(lib, "dbus_message_unref");
    *(void **)&send_block = dlsym(lib, "dbus_connection_send_with_reply_and_block");
    *(void **)&iter_init = dlsym(lib, "dbus_message_iter_init_append");
    *(void **)&iter_basic = dlsym(lib, "dbus_message_iter_append_basic");
    *(void **)&iter_open = dlsym(lib, "dbus_message_iter_open_container");
    *(void **)&iter_close = dlsym(lib, "dbus_message_iter_close_container");

    if (!err_init || !bus_get || !msg_new || !send_block || !iter_init || !iter_basic || !iter_open || !iter_close) {
        dlclose(lib);
        pn_set_err(err_out, "UNAVAILABLE: Required D-Bus symbols unavailable");
        return -1;
    }

    PnDBusError derr;
    memset(&derr, 0, sizeof(derr));
    err_init(&derr);

    /* DBUS_BUS_SESSION = 0 */
    void *conn = bus_get(0, &derr);
    if (!conn || (err_is_set && err_is_set(&derr))) {
        pn_set_err(err_out, derr.message ? derr.message : "UNAVAILABLE: Failed connecting to session D-Bus");
        if (err_free) err_free(&derr);
        dlclose(lib);
        return -1;
    }

    void *msg = msg_new(
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify"
    );
    if (!msg) {
        dlclose(lib);
        pn_set_err(err_out, "HARDWARE_ERROR: Failed allocating D-Bus notification message");
        return -1;
    }

    const char *app = app_name ? app_name : "PingNative";
    const char *sum = summary ? summary : "PingNative";
    const char *bdy = body ? body : "";
    const char *icon = "";
    uint32_t replaces_id = 0;
    int32_t expire_ms = 5000;

    PnDBusMessageIter iter, actions_iter, hints_iter;
    iter_init(msg, &iter);
    int ok = iter_basic(&iter, 's', &app)
        && iter_basic(&iter, 'u', &replaces_id)
        && iter_basic(&iter, 's', &icon)
        && iter_basic(&iter, 's', &sum)
        && iter_basic(&iter, 's', &bdy);
    if (ok && iter_open(&iter, 'a', "s", &actions_iter)) {
        ok = iter_close(&iter, &actions_iter);
    } else {
        ok = 0;
    }
    if (ok && iter_open(&iter, 'a', "{sv}", &hints_iter)) {
        ok = iter_close(&iter, &hints_iter);
    } else {
        ok = 0;
    }
    if (ok) {
        ok = iter_basic(&iter, 'i', &expire_ms);
    }

    int32_t rc = -1;
    if (ok) {
        void *reply = send_block(conn, msg, 1500, &derr);
        if (reply) {
            if (msg_unref) msg_unref(reply);
            rc = 0;
        } else {
            pn_set_err(err_out, derr.message ? derr.message : "UNAVAILABLE: Desktop notification service unavailable");
        }
    } else {
        pn_set_err(err_out, "HARDWARE_ERROR: Failed encoding D-Bus Notify message");
    }
    if (msg_unref) msg_unref(msg);
    if (err_free) err_free(&derr);
    dlclose(lib);
    return rc;
}

/* ---------------- V4L2 Camera Probe & D-Bus Hardware Services ---------------- */

int32_t pn_linux_camera_probe(char *out_buf, size_t out_len, char **err_out) {
    if (out_buf && out_len > 0) out_buf[0] = '\0';
    int saw_perm = 0;
    char dev[32];
    for (int idx = 0; idx < 4; idx++) {
        snprintf(dev, sizeof(dev), "/dev/video%d", idx);
        int fd = open(dev, O_RDWR | O_NONBLOCK);
        if (fd < 0) {
            if (errno == EACCES || errno == EPERM) saw_perm = 1;
            continue;
        }
        struct v4l2_capability cap;
        memset(&cap, 0, sizeof(cap));
        if (ioctl(fd, VIDIOC_QUERYCAP, &cap) == 0) {
            uint32_t caps = (cap.capabilities & V4L2_CAP_DEVICE_CAPS) ? cap.device_caps : cap.capabilities;
            if (caps & V4L2_CAP_VIDEO_CAPTURE) {
                if (out_buf && out_len > 0) {
                    snprintf(out_buf, out_len, "{\"device\":\"%s\",\"driver\":\"%s\",\"card\":\"%s\"}",
                             dev, (const char *)cap.driver, (const char *)cap.card);
                }
                close(fd);
                return 0;
            }
        }
        close(fd);
    }
    if (saw_perm) {
        pn_set_err(err_out, "PERMISSION_DENIED: V4L2 camera device access denied (/dev/video*)");
    } else {
        pn_set_err(err_out, "UNAVAILABLE: No V4L2 video capture device found at /dev/video*");
    }
    return -1;
}

int32_t pn_linux_dbus_has_service(const char *bus_name, int32_t system_bus) {
    if (!bus_name || !bus_name[0]) return 0;
    void *lib = dlopen("libdbus-1.so.3", RTLD_LAZY | RTLD_LOCAL);
    if (!lib) return 0;
    FnDbusErrorInit err_init = NULL;
    FnDbusErrorFree err_free = NULL;
    FnDbusErrorIsSet err_is_set = NULL;
    FnDbusBusGet bus_get = NULL;
    FnDbusMsgNewCall msg_new = NULL;
    FnDbusMsgUnref msg_unref = NULL;
    FnDbusConnSendBlock send_block = NULL;
    FnDbusIterInitAppend iter_init = NULL;
    FnDbusIterAppendBasic iter_basic = NULL;

    *(void **)&err_init = dlsym(lib, "dbus_error_init");
    *(void **)&err_free = dlsym(lib, "dbus_error_free");
    *(void **)&err_is_set = dlsym(lib, "dbus_error_is_set");
    *(void **)&bus_get = dlsym(lib, "dbus_bus_get");
    *(void **)&msg_new = dlsym(lib, "dbus_message_new_method_call");
    *(void **)&msg_unref = dlsym(lib, "dbus_message_unref");
    *(void **)&send_block = dlsym(lib, "dbus_connection_send_with_reply_and_block");
    *(void **)&iter_init = dlsym(lib, "dbus_message_iter_init_append");
    *(void **)&iter_basic = dlsym(lib, "dbus_message_iter_append_basic");

    if (!err_init || !bus_get || !msg_new || !send_block || !iter_init || !iter_basic) {
        dlclose(lib);
        return 0;
    }
    PnDBusError derr;
    memset(&derr, 0, sizeof(derr));
    err_init(&derr);
    /* DBUS_BUS_SESSION = 0, DBUS_BUS_SYSTEM = 1 */
    void *conn = bus_get(system_bus ? 1 : 0, &derr);
    if (!conn || (err_is_set && err_is_set(&derr))) {
        if (err_free) err_free(&derr);
        dlclose(lib);
        return 0;
    }
    void *msg = msg_new(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner"
    );
    int32_t found = 0;
    if (msg) {
        PnDBusMessageIter iter;
        iter_init(msg, &iter);
        if (iter_basic(&iter, 's', &bus_name)) {
            void *reply = send_block(conn, msg, 600, &derr);
            if (reply) {
                found = 1;
                if (msg_unref) msg_unref(reply);
            }
        }
        if (msg_unref) msg_unref(msg);
    }
    if (err_free) err_free(&derr);
    dlclose(lib);
    return found;
}

/* ---------------- Embedded Checkout WebKitGTK Modal (dlopen) ---------------- */

typedef int (*FnGtkInitCheck)(int *argc, char ***argv);
typedef void *(*FnGtkWindowNew)(int type);
typedef void (*FnGtkWindowSetTitle)(void *win, const char *title);
typedef void (*FnGtkWindowSetDefaultSize)(void *win, int w, int h);
typedef void (*FnGtkContainerAdd)(void *container, void *widget);
typedef void (*FnGtkWidgetShowAll)(void *widget);
typedef void (*FnGtkWidgetDestroy)(void *widget);
typedef void (*FnGtkMain)(void);
typedef void (*FnGtkMainQuit)(void);
typedef unsigned long (*FnGSignalConnectData)(
    void *instance, const char *detailed_signal, void *c_handler, void *data, void *destroy_data, int connect_flags
);
typedef unsigned int (*FnGIdleAdd)(int (*fn)(void *), void *data);
typedef void *(*FnWebkitWebViewNew)(void);
typedef void (*FnWebkitWebViewLoadUri)(void *wv, const char *uri);

typedef struct {
    void *window;
    FnGtkWidgetDestroy widget_destroy;
    FnGtkMainQuit main_quit;
    FnGIdleAdd idle_add;
    int closed;
} PnLinuxWebViewCtx;

static void on_pn_linux_window_destroy(void *widget, void *user_data) {
    (void)widget;
    PnLinuxWebViewCtx *ctx = (PnLinuxWebViewCtx *)user_data;
    if (ctx) {
        ctx->closed = 1;
        if (ctx->main_quit) ctx->main_quit();
    }
}

static int on_pn_linux_idle_close(void *user_data) {
    PnLinuxWebViewCtx *ctx = (PnLinuxWebViewCtx *)user_data;
    if (ctx && !ctx->closed) {
        ctx->closed = 1;
        if (ctx->window && ctx->widget_destroy) {
            ctx->widget_destroy(ctx->window);
        }
        if (ctx->main_quit) ctx->main_quit();
    }
    return 0; /* G_SOURCE_REMOVE */
}

int32_t pn_linux_run_webview_modal(
    const char *title_c,
    const char *url_c,
    int32_t width,
    int32_t height,
    uintptr_t *handle_slot
) {
    if (!url_c || !url_c[0]) return -1;
    void *lib_gtk = dlopen("libgtk-3.so.0", RTLD_LAZY | RTLD_LOCAL);
    void *lib_wk = dlopen("libwebkit2gtk-4.1.so.0", RTLD_LAZY | RTLD_LOCAL);
    if (!lib_wk) lib_wk = dlopen("libwebkit2gtk-4.0.so.37", RTLD_LAZY | RTLD_LOCAL);
    void *lib_glib = dlopen("libglib-2.0.so.0", RTLD_LAZY | RTLD_LOCAL);
    void *lib_gobj = dlopen("libgobject-2.0.so.0", RTLD_LAZY | RTLD_LOCAL);
    if (!lib_gtk || !lib_wk || !lib_glib || !lib_gobj) {
        if (lib_gtk) dlclose(lib_gtk);
        if (lib_wk) dlclose(lib_wk);
        if (lib_glib) dlclose(lib_glib);
        if (lib_gobj) dlclose(lib_gobj);
        return -1;
    }

    FnGtkInitCheck gtk_init_check_fn = NULL;
    FnGtkWindowNew gtk_window_new_fn = NULL;
    FnGtkWindowSetTitle gtk_window_set_title_fn = NULL;
    FnGtkWindowSetDefaultSize gtk_window_set_default_size_fn = NULL;
    FnGtkContainerAdd gtk_container_add_fn = NULL;
    FnGtkWidgetShowAll gtk_widget_show_all_fn = NULL;
    FnGtkWidgetDestroy gtk_widget_destroy_fn = NULL;
    FnGtkMain gtk_main_fn = NULL;
    FnGtkMainQuit gtk_main_quit_fn = NULL;
    FnGSignalConnectData g_signal_connect_data_fn = NULL;
    FnGIdleAdd g_idle_add_fn = NULL;
    FnWebkitWebViewNew webkit_web_view_new_fn = NULL;
    FnWebkitWebViewLoadUri webkit_web_view_load_uri_fn = NULL;

    *(void **)&gtk_init_check_fn = dlsym(lib_gtk, "gtk_init_check");
    *(void **)&gtk_window_new_fn = dlsym(lib_gtk, "gtk_window_new");
    *(void **)&gtk_window_set_title_fn = dlsym(lib_gtk, "gtk_window_set_title");
    *(void **)&gtk_window_set_default_size_fn = dlsym(lib_gtk, "gtk_window_set_default_size");
    *(void **)&gtk_container_add_fn = dlsym(lib_gtk, "gtk_container_add");
    *(void **)&gtk_widget_show_all_fn = dlsym(lib_gtk, "gtk_widget_show_all");
    *(void **)&gtk_widget_destroy_fn = dlsym(lib_gtk, "gtk_widget_destroy");
    *(void **)&gtk_main_fn = dlsym(lib_gtk, "gtk_main");
    *(void **)&gtk_main_quit_fn = dlsym(lib_gtk, "gtk_main_quit");
    *(void **)&g_signal_connect_data_fn = dlsym(lib_gobj, "g_signal_connect_data");
    *(void **)&g_idle_add_fn = dlsym(lib_glib, "g_idle_add");
    *(void **)&webkit_web_view_new_fn = dlsym(lib_wk, "webkit_web_view_new");
    *(void **)&webkit_web_view_load_uri_fn = dlsym(lib_wk, "webkit_web_view_load_uri");

    if (!gtk_init_check_fn || !gtk_window_new_fn || !gtk_container_add_fn ||
        !gtk_widget_show_all_fn || !gtk_main_fn || !gtk_main_quit_fn ||
        !g_signal_connect_data_fn || !webkit_web_view_new_fn || !webkit_web_view_load_uri_fn ||
        !gtk_init_check_fn(NULL, NULL)) {
        dlclose(lib_gtk);
        dlclose(lib_wk);
        dlclose(lib_glib);
        dlclose(lib_gobj);
        return -1;
    }

    void *win = gtk_window_new_fn(0);
    void *wv = webkit_web_view_new_fn();
    if (!win || !wv) {
        dlclose(lib_gtk);
        dlclose(lib_wk);
        dlclose(lib_glib);
        dlclose(lib_gobj);
        return -1;
    }

    if (gtk_window_set_title_fn) {
        gtk_window_set_title_fn(win, title_c ? title_c : "Checkout");
    }
    if (gtk_window_set_default_size_fn) {
        gtk_window_set_default_size_fn(win, width > 320 ? width : 540, height > 320 ? height : 760);
    }

    PnLinuxWebViewCtx *ctx = (PnLinuxWebViewCtx *)calloc(1, sizeof(PnLinuxWebViewCtx));
    if (!ctx) {
        if (gtk_widget_destroy_fn) gtk_widget_destroy_fn(win);
        dlclose(lib_gtk);
        dlclose(lib_wk);
        dlclose(lib_glib);
        dlclose(lib_gobj);
        return -1;
    }
    ctx->window = win;
    ctx->widget_destroy = gtk_widget_destroy_fn;
    ctx->main_quit = gtk_main_quit_fn;
    ctx->idle_add = g_idle_add_fn;
    ctx->closed = 0;

    g_signal_connect_data_fn(win, "destroy", (void *)on_pn_linux_window_destroy, ctx, NULL, 0);
    gtk_container_add_fn(win, wv);
    webkit_web_view_load_uri_fn(wv, url_c);
    gtk_widget_show_all_fn(win);

    if (handle_slot) {
        __atomic_store_n(handle_slot, (uintptr_t)ctx, __ATOMIC_SEQ_CST);
    }
    gtk_main_fn();
    if (handle_slot) {
        __atomic_store_n(handle_slot, (uintptr_t)0, __ATOMIC_SEQ_CST);
    }
    free(ctx);

    dlclose(lib_gtk);
    dlclose(lib_wk);
    dlclose(lib_glib);
    dlclose(lib_gobj);
    return 0;
}

void pn_linux_close_webview_modal(uintptr_t modal_handle) {
    if (modal_handle == 0) return;
    PnLinuxWebViewCtx *ctx = (PnLinuxWebViewCtx *)modal_handle;
    if (ctx->idle_add) {
        ctx->idle_add(on_pn_linux_idle_close, ctx);
    }
}
