<!--- vybe-test: cf/loops/list_and_array_loop --->
<cfset items = "red,green,blue">
<cfset joined = "">
<cfloop list="#items#" index="c">
  <cfset joined = joined & c & "|">
</cfloop>
<cfset __check(joined, "red|green|blue|")>

<cfset nums = [10, 20, 30]>
<cfset sum = 0>
<cfloop array="#nums#" index="n">
  <cfset sum = sum + n>
</cfloop>
<cfset __checkNum(sum, 60)>
