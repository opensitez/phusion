<!--- vybe-test: cf/exceptions/try_catch_finally --->
<cfset caught = false>
<cfset cleaned = false>
<cfset msg = "">

<cftry>
  <cfthrow type="Application" message="boom">
  <cfcatch type="Application">
    <cfset caught = true>
    <cfset msg = cfcatch.message>
  </cfcatch>
  <cffinally>
    <cfset cleaned = true>
  </cffinally>
</cftry>

<cfset __assert(caught, "expected catch block to run")>
<cfset __assert(cleaned, "expected finally block to run")>
<cfset __check(msg, "boom")>
