#include <jni.h>
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include "pinarium.h"

#define JNI_METHOD(ret, name) JNIEXPORT ret JNICALL Java_io_github_devalisina_pinarium_NativeBridge_##name
#define UNUSED(x) ((void)(x))

static pn_session *session(jlong handle) {
    return (pn_session *)(uintptr_t)handle;
}

static void throw_class(JNIEnv *env, const char *class_name, const char *message) {
    if ((*env)->ExceptionCheck(env)) return;
    jclass type = (*env)->FindClass(env, class_name);
    if (type != NULL) {
        (*env)->ThrowNew(env, type, message);
        (*env)->DeleteLocalRef(env, type);
    }
}

static jbyteArray byte_array(JNIEnv *env, const void *data, size_t size) {
    if (size > INT32_MAX) {
        throw_class(env, "java/lang/IllegalStateException", "Native buffer exceeds Java array limit");
        return NULL;
    }
    jbyteArray result = (*env)->NewByteArray(env, (jsize)size);
    if (result && size) {
        (*env)->SetByteArrayRegion(env, result, 0, (jsize)size, (const jbyte *)data);
    }
    return result;
}

static void throw_native(JNIEnv *env, pn_session *s) {
    if ((*env)->ExceptionCheck(env)) return;
    const char *message = pn_last_error(s);
    if (!message || !*message) message = "Native simulation operation failed";
    jbyteArray data = byte_array(env, message, strlen(message));
    if (!data || (*env)->ExceptionCheck(env)) return;
    jclass string_class = (*env)->FindClass(env, "java/lang/String");
    if (!string_class) return;
    jmethodID string_ctor = (*env)->GetMethodID(env, string_class, "<init>", "([BLjava/lang/String;)V");
    if (!string_ctor) return;
    jstring charset = (*env)->NewStringUTF(env, "UTF-8");
    if (!charset) return;
    jstring text = (*env)->NewObject(env, string_class, string_ctor, data, charset);
    if (!text || (*env)->ExceptionCheck(env)) return;
    jclass error_class = (*env)->FindClass(env, "io/github/devalisina/pinarium/PinariumException");
    if (!error_class) return;
    jmethodID error_ctor = (*env)->GetMethodID(env, error_class, "<init>", "(Ljava/lang/String;)V");
    if (!error_ctor) return;
    jthrowable error = (*env)->NewObject(env, error_class, error_ctor, text);
    if (error) (*env)->Throw(env, error);
}

static int checked(JNIEnv *env, pn_session *s, int status) {
    if (status == PN_ERROR) {
        throw_native(env, s);
        return 0;
    }
    return 1;
}

static char *cstring(JNIEnv *env, jbyteArray input) {
    if (!input) {
        throw_class(env, "java/lang/NullPointerException", "UTF-8 input");
        return NULL;
    }
    jsize size = (*env)->GetArrayLength(env, input);
    char *data = malloc((size_t)size + 1);
    if (!data) {
        throw_class(env, "java/lang/OutOfMemoryError", "UTF-8 input allocation failed");
        return NULL;
    }
    (*env)->GetByteArrayRegion(env, input, 0, size, (jbyte *)data);
    if ((*env)->ExceptionCheck(env)) { free(data); return NULL; }
    if (memchr(data, 0, (size_t)size)) {
        free(data);
        throw_class(env, "java/lang/IllegalArgumentException", "Embedded NUL");
        return NULL;
    }
    data[size] = 0;
    return data;
}

static jbyte *input_bytes(JNIEnv *env, jbyteArray input, jsize *size) {
    if (!input) {
        throw_class(env, "java/lang/NullPointerException", "Byte array");
        return NULL;
    }
    *size = (*env)->GetArrayLength(env, input);
    return (*env)->GetByteArrayElements(env, input, NULL);
}

JNI_METHOD(jint, abiVersion)(JNIEnv *env, jclass cls) {
    UNUSED(env); UNUSED(cls); return (jint)pn_abi_version();
}
JNI_METHOD(jlong, create)(JNIEnv *env, jclass cls, jbyteArray json) {
    UNUSED(cls);
    char *config = cstring(env, json);
    if (!config) return 0;
    pn_session *s = pn_create(config);
    free(config);
    if (!s) throw_native(env, NULL);
    return (jlong)(uintptr_t)s;
}
JNI_METHOD(void, destroy)(JNIEnv *env, jclass cls, jlong h) {
    UNUSED(env); UNUSED(cls); pn_destroy(session(h));
}
JNI_METHOD(void, loadRom)(JNIEnv *env, jclass cls, jlong h, jbyteArray data) {
    UNUSED(cls);
    jsize n; jbyte *p = input_bytes(env, data, &n);
    if (!p) return;
    int status = pn_load_rom(session(h), (const uint8_t *)p, (size_t)n);
    (*env)->ReleaseByteArrayElements(env, data, p, JNI_ABORT);
    checked(env, session(h), status);
}
JNI_METHOD(void, writeFlash)(JNIEnv *env, jclass cls, jlong h, jlong offset, jbyteArray data) {
    UNUSED(cls);
    if (offset < 0 || (uint64_t)offset > SIZE_MAX) {
        throw_class(env, "java/lang/IllegalArgumentException", "Invalid flash offset");
        return;
    }
    jsize n; jbyte *p = input_bytes(env, data, &n);
    if (!p) return;
    int status = pn_write_flash(session(h), (size_t)offset, (const uint8_t *)p, (size_t)n);
    (*env)->ReleaseByteArrayElements(env, data, p, JNI_ABORT);
    checked(env, session(h), status);
}
#define VOID_OPERATION(name, function) \
    JNI_METHOD(void, name)(JNIEnv *env, jclass cls, jlong h) { \
        UNUSED(cls); checked(env, session(h), function(session(h))); \
    }
VOID_OPERATION(boot, pn_boot)
VOID_OPERATION(pause, pn_pause)
VOID_OPERATION(resume, pn_resume)
VOID_OPERATION(stop, pn_stop)

JNI_METHOD(jint, run)(JNIEnv *env, jclass cls, jlong h, jlong budget) {
    UNUSED(cls);
    if (budget <= 0) {
        throw_class(env, "java/lang/IllegalArgumentException", "Budget must be positive");
        return -1;
    }
    int status = pn_run(session(h), (uint64_t)budget);
    checked(env, session(h), status);
    return (jint)status;
}
JNI_METHOD(jlong, reset)(JNIEnv *env, jclass cls, jlong h) {
    UNUSED(cls); uint32_t cause = 0;
    checked(env, session(h), pn_reset(session(h), &cause));
    return (jlong)cause;
}
JNI_METHOD(jlongArray, clock)(JNIEnv *env, jclass cls, jlong h) {
    UNUSED(cls);
    uint64_t cycle = 0, hz = 0;
    if (!checked(env, session(h), pn_clock(session(h), &cycle, &hz))) return NULL;
    jlong values[] = {(jlong)cycle, (jlong)hz};
    jlongArray result = (*env)->NewLongArray(env, 2);
    if (result) (*env)->SetLongArrayRegion(env, result, 0, 2, values);
    return result;
}
JNI_METHOD(void, setParameter)(JNIEnv *env, jclass cls, jlong h, jbyteArray id, jbyteArray key, jbyteArray value) {
    UNUSED(cls);
    char *i = cstring(env, id);
    if (!i) return;
    char *k = cstring(env, key);
    if (!k) { free(i); return; }
    char *v = cstring(env, value);
    if (v) {
        int status = pn_set_parameter(session(h), i, k, v);
        free(v);
        checked(env, session(h), status);
    }
    free(k); free(i);
}
typedef int32_t (*json_operation)(pn_session *, char **);
static jbyteArray json_result(JNIEnv *env, pn_session *s, json_operation op) {
    char *json = NULL;
    if (!checked(env, s, op(s, &json))) return NULL;
    jbyteArray result = byte_array(env, json, json ? strlen(json) : 0);
    pn_free_string(json);
    return result;
}
#define JSON_OPERATION(name, function) \
    JNI_METHOD(jbyteArray, name)(JNIEnv *env, jclass cls, jlong h) { \
        UNUSED(cls); return json_result(env, session(h), function); \
    }
JSON_OPERATION(snapshot, pn_snapshot)
JSON_OPERATION(capabilities, pn_capabilities)
JSON_OPERATION(takeEvents, pn_take_events)

JNI_METHOD(jbyteArray, takeUart)(JNIEnv *env, jclass cls, jlong h) {
    UNUSED(cls);
    uint8_t *data = NULL; size_t n = 0;
    if (!checked(env, session(h), pn_take_uart(session(h), &data, &n))) return NULL;
    jbyteArray result = byte_array(env, data, n);
    pn_free_bytes(data, n);
    return result;
}
JNI_METHOD(jint, sendUart)(JNIEnv *env, jclass cls, jlong h, jint port, jbyteArray data) {
    UNUSED(cls);
    if (port < 0) {
        throw_class(env, "java/lang/IllegalArgumentException", "Negative UART port");
        return 0;
    }
    jsize n; jbyte *p = input_bytes(env, data, &n);
    if (!p) return 0;
    size_t accepted = 0;
    int status = pn_send_uart(session(h), (uint32_t)port, (const uint8_t *)p, (size_t)n, &accepted);
    (*env)->ReleaseByteArrayElements(env, data, p, JNI_ABORT);
    checked(env, session(h), status);
    return (jint)accepted;
}
JNI_METHOD(jint, pushPcm)(JNIEnv *env, jclass cls, jlong h, jint port, jshortArray samples) {
    UNUSED(cls);
    if (!samples) {
        throw_class(env, "java/lang/NullPointerException", "PCM samples");
        return 0;
    }
    jsize n = (*env)->GetArrayLength(env, samples);
    if (port < 0 || (n & 1)) {
        throw_class(env, "java/lang/IllegalArgumentException", "Invalid PCM input");
        return 0;
    }
    jshort *p = (*env)->GetShortArrayElements(env, samples, NULL);
    if (!p) return 0;
    size_t accepted = 0;
    int status = pn_push_pcm(session(h), (uint32_t)port, (const int16_t *)p, (size_t)n / 2, &accepted);
    (*env)->ReleaseShortArrayElements(env, samples, p, JNI_ABORT);
    checked(env, session(h), status);
    return (jint)accepted;
}
JNI_METHOD(jbyteArray, audioSnapshot)(JNIEnv *env, jclass cls, jlong h, jlongArray metadata) {
    UNUSED(cls);
    if (!metadata || (*env)->GetArrayLength(env, metadata) != 2) {
        throw_class(env, "java/lang/IllegalArgumentException", "Invalid audio metadata");
        return NULL;
    }
    uint8_t *data = NULL; size_t n = 0; uint32_t rate = 0; uint64_t frames = 0;
    if (!checked(env, session(h), pn_audio_snapshot(session(h), &data, &n, &rate, &frames))) return NULL;
    jbyteArray result = byte_array(env, data, n);
    pn_free_bytes(data, n);
    if (result && !(*env)->ExceptionCheck(env)) {
        jlong values[] = {(jlong)rate, (jlong)frames};
        (*env)->SetLongArrayRegion(env, metadata, 0, 2, values);
    }
    return result;
}

JNI_METHOD(jbyteArray, debug)(JNIEnv *env, jclass cls, jlong h, jbyteArray request) {
    UNUSED(cls);
    char *input = cstring(env, request);
    if (!input) return NULL;
    char *result = NULL;
    int status = pn_debug(session(h), input, &result);
    free(input);
    if (!checked(env, session(h), status)) return NULL;
    jbyteArray bytes = byte_array(env, result, strlen(result));
    pn_free_string(result);
    return bytes;
}

JNI_METHOD(jbyteArray, network)(JNIEnv *env, jclass cls, jlong h, jbyteArray request, jbyteArray data) {
    UNUSED(cls);
    char *input=cstring(env,request);
    if(!input)return NULL;
    jsize n=0;
    jbyte *p=input_bytes(env,data,&n);
    if(!p){free(input);return NULL;}
    char *result=NULL;
    int status=pn_network(session(h),input,(const uint8_t *)p,(size_t)n,&result);
    (*env)->ReleaseByteArrayElements(env,data,p,JNI_ABORT);
    free(input);
    if(!checked(env,session(h),status))return NULL;
    jbyteArray output=byte_array(env,result,strlen(result));
    pn_free_string(result);
    return output;
}

typedef struct { JavaVM *vm; jobject callback; jmethodID dispatch; } model_context;
static void model_release(void *opaque) {
    model_context *context = opaque;
    if (!context) return;
    JNIEnv *env = NULL;
    if ((*context->vm)->GetEnv(context->vm, (void **)&env, JNI_VERSION_1_6) == JNI_OK)
        (*env)->DeleteGlobalRef(env, context->callback);
    free(context);
}
static int32_t model_call(void *opaque, const char *request, char *response, size_t capacity) {
    model_context *context = opaque;
    JNIEnv *env = NULL;
    if ((*context->vm)->GetEnv(context->vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) return -1;
    if ((*env)->PushLocalFrame(env, 8) != JNI_OK) { (*env)->ExceptionClear(env); return -1; }
    int32_t status = -1;
    jbyteArray input = byte_array(env, request, strlen(request));
    if (input && !(*env)->ExceptionCheck(env)) {
        jbyteArray output = (jbyteArray)(*env)->CallObjectMethod(env, context->callback, context->dispatch, input);
        if (output && !(*env)->ExceptionCheck(env)) {
            jsize n = (*env)->GetArrayLength(env, output);
            if ((size_t)n < capacity) {
                (*env)->GetByteArrayRegion(env, output, 0, n, (jbyte *)response);
                if (!(*env)->ExceptionCheck(env) && !memchr(response, 0, (size_t)n)) {
                    response[n] = 0; status = 0;
                }
            }
        }
    }
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    (*env)->PopLocalFrame(env, NULL);
    return status;
}
JNI_METHOD(jlong, createHost)(JNIEnv *env, jclass cls, jbyteArray circuit, jbyteArray definitions, jobject callback) {
    UNUSED(cls);
    char *c = cstring(env, circuit);
    if (!c) return 0;
    char *d = cstring(env, definitions);
    if (!d) { free(c); return 0; }
    model_context *context = calloc(1, sizeof(*context));
    if (!context) { free(c); free(d); throw_class(env,"java/lang/OutOfMemoryError","Host model context"); return 0; }
    if (!callback || (*env)->GetJavaVM(env, &context->vm) != JNI_OK) {
        free(c); free(d); free(context); throw_class(env,"java/lang/IllegalArgumentException","Invalid host model callback"); return 0;
    }
    jclass type = (*env)->GetObjectClass(env, callback);
    if (type) context->dispatch = (*env)->GetMethodID(env,type,"dispatch","([B)[B");
    if (context->dispatch && !(*env)->ExceptionCheck(env)) context->callback = (*env)->NewGlobalRef(env,callback);
    if (!context->callback || (*env)->ExceptionCheck(env)) {
        if (context->callback) (*env)->DeleteGlobalRef(env,context->callback);
        free(c); free(d); free(context); return 0;
    }
    pn_session *s = pn_create_host(c,d,model_call,context,model_release);
    free(c); free(d);
    if (!s) throw_native(env,NULL);
    return (jlong)(uintptr_t)s;
}
