<!---
  Application.cfc lifecycle demo: onApplicationStart / onRequestStart /
  onRequestEnd / onError. Datasource-free — exercises the request pipeline only.
--->
component {
  this.name = "cf2phpLifecycleDemo";
  this.sessionManagement = false;

  function onApplicationStart() {
    application.starts = (application.starts ?: 0) + 1;
    application.booted = true;
    return true;
  }

  function onRequestStart(target) {
    application.requestStarts = (application.requestStarts ?: 0) + 1;
    if (findNoCase("abort.", target)) {
      writeOutput("aborted by onRequestStart" & chr(10));
      return false;
    }
    return true;
  }

  function onRequestEnd(target) {
    writeOutput("onRequestEnd:" & target & chr(10));
  }

  function onError(exception, eventName) {
    writeOutput("onError:" & (exception.message ?: "unknown") & chr(10));
  }

  function onMissingTemplate(target) {
    writeOutput("onMissingTemplate:" & target & chr(10));
  }
}
