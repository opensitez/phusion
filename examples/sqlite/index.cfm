<!---
  SQLite / PDO datasource example: schema, seed, CRUD, transactions.
  Run: ./cfrun examples/sqlite/index.cfm

  Datasource "demo" is defined in Application.cfc (sqlite :memory: by default).
--->
<cfif NOT application.demoBooted>
  <cfthrow message="Application.cfc onApplicationStart did not run">
</cfif>
<cfoutput>Infusion SQLite demo (Application.cfc ok)#chr(10)#</cfoutput>

<cfinclude template="includes/schema.cfm">
<cfinclude template="includes/seed.cfm">
<cfinclude template="includes/crud.cfm">
<cfinclude template="includes/transactions.cfm">
<cfinclude template="includes/advanced.cfm">

<!--- In-memory query helpers still work alongside PDO results --->
<cfset summary = queryNew("metric,value", "varchar,varchar")>
<cfset queryAddRow(summary, 2)>
<cfset querySetCell(summary, "metric", "engine", 1)>
<cfset querySetCell(summary, "value", "sqlite+pdo", 1)>
<cfset querySetCell(summary, "metric", "status", 2)>
<cfset querySetCell(summary, "value", "ok", 2)>

<cfoutput>#chr(10)#Summary:#chr(10)#</cfoutput>
<cfloop query="summary">
  <cfoutput>  #metric#=#value##chr(10)#</cfoutput>
</cfloop>

<cfif compare(queryGetCell(summary, "value", 2), "ok") NEQ 0>
  <cfthrow message="Summary self-check failed">
</cfif>

<cfoutput>#chr(10)#All SQLite demo checks passed.#chr(10)#</cfoutput>
