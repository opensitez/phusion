<!--- vybe-test: cf/variables/string_concat --->
<cfset first = "Hello">
<cfset second = "World">
<cfset result = first & ", " & second & "!">
<cfif result NEQ "Hello, World!">
<cfthrow message="Expected 'Hello, World!', got '#result#'">
</cfif>
