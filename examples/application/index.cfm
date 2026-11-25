<!--- Lifecycle happy path: Application.cfc must have booted. --->
<cfif NOT application.booted>
  <cfthrow message="onApplicationStart did not run">
</cfif>
<cfset settings = getApplicationSettings()>
<cfif settings.name NEQ "cf2phpLifecycleDemo">
  <cfthrow message="getApplicationSettings name mismatch">
</cfif>
<cfoutput>lifecycle ok starts=#application.starts# requestStarts=#application.requestStarts# name=#settings.name##chr(10)#</cfoutput>
