<!--- vybe-test: cf/functions/basic_function --->
<cffunction name="add" access="public" returntype="numeric">
  <cfargument name="a" type="numeric" required="true">
  <cfargument name="b" type="numeric" default="10">
  <cfreturn a + b>
</cffunction>

<cffunction name="greet" returntype="string">
  <cfargument name="name" type="string" default="World">
  <cfreturn "Hello, " & name & "!">
</cffunction>

<cfset __checkNum(add(5, 7), 12)>
<cfset __checkNum(add(5), 15)>
<cfset __check(greet("Alice"), "Hello, Alice!")>
<cfset __check(greet(), "Hello, World!")>
