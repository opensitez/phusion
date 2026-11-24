<!--- vybe-test: cf/variables/set_and_get --->
<cfset x = 42>
<cfset y = x>
<cfif y NEQ 42>
<cfthrow message="Expected 42, got '#y#'">
</cfif>
