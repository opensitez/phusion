<!--- vybe-test: cf/builtins/arrays_and_strings --->
<cfset arr = [1, 2, 3]>
<cfset arrayAppend(arr, 4)>
<cfset __checkNum(arrayLen(arr), 4)>
<cfset __checkNum(arraySum(arr), 10)>
<cfset __checkNum(arrayMax(arr), 4)>
<cfset __checkNum(arrayMin(arr), 1)>

<cfset s = "  Hello, ColdFusion!  ">
<cfset s = trim(s)>
<cfset __check(s, "Hello, ColdFusion!")>
<cfset __check(ucase(left(s, 5)), "HELLO")>
<cfset __check(lcase(right(s, 11)), "coldfusion!")>
<cfset __checkNum(len(s), 18)>
<cfset __check(replace(s, "ColdFusion", "PHP"), "Hello, PHP!")>
