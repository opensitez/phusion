<!---
  Application.cfc — ColdFusion-native datasource config for the SQLite demo.
--->
component {
  this.name = "cf2phpSqliteDemo";
  this.sessionManagement = false;

  this.datasources = {
    demo = {
      driver = "sqlite",
      path = ":memory:"
    }
  };
  this.datasource = "demo";

  function onApplicationStart() {
    application.demoBooted = true;
    return true;
  }

  function onRequestStart(target) {
    return true;
  }
}
