<!--- vybe-test: cf/variables/arithmetic --->
<cfset a = 10>
<cfset b = 3>
<cfset sum = a + b>
<cfset diff = a - b>
<cfset prod = a * b>
<cfset quot = a / b>
<cfset modulo = a MOD b>
<cfif sum NEQ 13><cfthrow message="sum: got #sum#"></cfif>
<cfif diff NEQ 7><cfthrow message="diff: got #diff#"></cfif>
<cfif prod NEQ 30><cfthrow message="prod: got #prod#"></cfif>
<cfif modulo NEQ 1><cfthrow message="mod: got #modulo#"></cfif>
