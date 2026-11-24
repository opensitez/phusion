<!--- vybe-test: cf/control_flow/if_else --->
<cfset score = 85>
<cfif score GTE 90>
  <cfset grade = "A">
<cfelseif score GTE 80>
  <cfset grade = "B">
<cfelseif score GTE 70>
  <cfset grade = "C">
<cfelse>
  <cfset grade = "F">
</cfif>
<cfif grade NEQ "B"><cfthrow message="Expected B, got #grade#"></cfif>
