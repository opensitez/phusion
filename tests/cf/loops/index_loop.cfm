<!--- vybe-test: cf/loops/index_loop --->
<cfset total = 0>
<cfloop index="i" from="1" to="5">
  <cfset total = total + i>
</cfloop>
<cfset __checkNum(total, 15)>

<cfset evens = 0>
<cfloop index="j" from="2" to="10" step="2">
  <cfif j EQ 6>
    <cfcontinue>
  </cfif>
  <cfif j GT 8>
    <cfbreak>
  </cfif>
  <cfset evens = evens + j>
</cfloop>
<cfset __checkNum(evens, 14)>
