<!---
  Application.cfc — ColdFusion-native datasource config for the MySQL demo.

  Defaults assume a typical local MySQL install (root, empty password, database `test`).
  Change username / password / database below to your own credentials before running.
--->
component {
  this.name = "cf2phpMysqlDemo";
  this.sessionManagement = false;

  // Use your own credentials here
  this.datasources = {
    demo = {
      driver = "MySQL5",
      host = "127.0.0.1",
      port = "3306",
      database = "test",
      username = "root",
      password = ""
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
