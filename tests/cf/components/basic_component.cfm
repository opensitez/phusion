<!--- vybe-test: cf/components/basic_component --->
<cfcomponent displayname="Counter">
  <cfproperty name="count" type="numeric" default="0">

  <cffunction name="inc" access="public" returntype="numeric">
    <cfargument name="by" type="numeric" default="1">
    <cfset this.count = this.count + by>
    <cfreturn this.count>
  </cffunction>

  <cffunction name="getCount" access="public" returntype="numeric">
    <cfreturn this.count>
  </cffunction>
</cfcomponent>

<cfset c = new Counter()>
<cfset __checkNum(c.inc(2), 2)>
<cfset __checkNum(c.inc(), 3)>
<cfset __checkNum(c.getCount(), 3)>
