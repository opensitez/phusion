<!--- vybe-test: cf/builtins/structs_and_lists --->
<cfset user = { name: "Alice", role: "admin" }>
<cfset __check(user.name, "Alice")>
<cfset __assert(structKeyExists(user, "role"), "role key should exist")>
<cfset __checkNum(structCount(user), 2)>
<cfset structInsert(user, "active", true)>
<cfset __checkNum(structCount(user), 3)>

<cfset lst = "a,b,c">
<cfset lst = listAppend(lst, "d")>
<cfset __checkNum(listLen(lst), 4)>
<cfset __check(listGetAt(lst, 2), "b")>
<cfset __check(listFirst(lst), "a")>
<cfset __check(listLast(lst), "d")>
