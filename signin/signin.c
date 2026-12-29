/* Puts signin.js into every page of the sign-in browser, apart from the page's own scripts. */
#include <unistd.h>
#include <wpe/webkit-web-process-extension.h>

static WebKitScriptWorld *world;
static char *script;

/* The browser is started with --webprocess-failure=exit, so this closes it and Noctorium comes back. */
static void leave(void) { _exit(0); }

static void ready(WebKitScriptWorld *in, WebKitWebPage *page, WebKitFrame *frame, gpointer data) {
    if (!webkit_frame_is_main_frame(frame)) return;
    JSCContext *context = webkit_frame_get_js_context_for_script_world(frame, in);
    JSCValue *leaves = jsc_value_new_function(context, "leave", G_CALLBACK(leave), NULL, NULL, G_TYPE_NONE, 0);
    jsc_context_set_value(context, "noctoriumLeave", leaves);
    g_object_unref(leaves);
    JSCValue *done = jsc_context_evaluate(context, script, -1);
    g_object_unref(done);
    g_object_unref(context);
}

G_MODULE_EXPORT void webkit_web_process_extension_initialize(WebKitWebProcessExtension *extension) {
    if (!g_file_get_contents("/opt/noctorium-tv/current/signin/signin.js", &script, NULL, NULL)) return;
    world = webkit_script_world_new();
    g_signal_connect(world, "window-object-cleared", G_CALLBACK(ready), NULL);
}
