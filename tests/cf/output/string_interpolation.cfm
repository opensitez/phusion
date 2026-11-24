<!--- vybe-test: cf/output/string_interpolation --->
<cfset name = "Alice">
<cfset age = 30>
<cfset result = "Name: #name#, Age: #age#">
<cfif result NEQ "Name: Alice, Age: 30">
<cfthrow message="Expected 'Name: Alice, Age: 30', got '#result#'">
</cfif>
