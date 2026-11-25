<!--- MySQL stored-proc demo. Configure credentials in Application.cfc (defaults: root / empty / test). --->
<cfif NOT application.demoBooted>
  <cfthrow message="Application.cfc onApplicationStart did not run">
</cfif>
<cfoutput>Infusion MySQL stored-proc demo (Application.cfc ok)#chr(10)#</cfoutput>

<!--- IN + OUT params --->
<cfstoredproc procedure="sp_echo_out" datasource="demo" result="echoMeta" returncode="yes">
  <cfprocparam type="in" cfsqltype="cf_sql_varchar" value="SKU-TEA">
  <cfprocparam type="out" cfsqltype="cf_sql_varchar" variable="outName" maxlength="100">
  <cfprocparam type="out" cfsqltype="cf_sql_decimal" variable="outPrice" scale="2">
</cfstoredproc>
<cfif compare(outName, "Green Tea") NEQ 0>
  <cfthrow message="Expected OUT name Green Tea, got #outName#">
</cfif>
<cfif outPrice NEQ 4.50>
  <cfthrow message="Expected OUT price 4.50, got #outPrice#">
</cfif>
<cfif echoMeta.statusCode NEQ 0>
  <cfthrow message="Expected statusCode 0, got #echoMeta.statusCode#">
</cfif>
<cfoutput>OUT params ok: #outName# @ #outPrice# (exec=#numberFormat(echoMeta.executionTime, '0.00')#ms)#chr(10)#</cfoutput>

<!--- INOUT --->
<cfset n = 41>
<cfstoredproc procedure="sp_bump_inout" datasource="demo">
  <cfprocparam type="inout" cfsqltype="cf_sql_integer" value="#n#" variable="n">
</cfstoredproc>
<cfif n NEQ 42>
  <cfthrow message="Expected INOUT bump to 42, got #n#">
</cfif>
<cfoutput>INOUT ok: n=#n##chr(10)#</cfoutput>

<!--- Single result set --->
<cfstoredproc procedure="sp_list_products" datasource="demo">
  <cfprocparam type="in" cfsqltype="cf_sql_integer" value="1">
  <cfprocresult name="products">
</cfstoredproc>
<cfif queryRecordCount(products) NEQ 3>
  <cfthrow message="Expected 3 products, got #queryRecordCount(products)#">
</cfif>
<cfoutput>list_products ok: #queryRecordCount(products)# rows#chr(10)#</cfoutput>

<!--- Multi resultset + maxrows on set 2 --->
<cfstoredproc procedure="sp_product_report" datasource="demo">
  <cfprocresult name="catalog" resultset="1">
  <cfprocresult name="units" resultset="2" maxrows="1">
</cfstoredproc>
<cfif queryRecordCount(catalog) NEQ 3>
  <cfthrow message="Expected catalog 3 rows, got #queryRecordCount(catalog)#">
</cfif>
<cfif queryRecordCount(units) NEQ 1>
  <cfthrow message="Expected units maxrows=1, got #queryRecordCount(units)#">
</cfif>
<cfoutput>multi-resultset ok: catalog=#queryRecordCount(catalog)# units=#queryRecordCount(units)##chr(10)#</cfoutput>

<!--- Script form --->
<cfscript>
  storedproc procedure="sp_echo_out" datasource="demo" {
    procparam type="in" cfsqltype="cf_sql_varchar" value="SKU-MUG";
    procparam type="out" cfsqltype="cf_sql_varchar" variable="scriptName";
    procparam type="out" cfsqltype="cf_sql_decimal" variable="scriptPrice";
  }
</cfscript>
<cfif compare(scriptName, "Ceramic Mug") NEQ 0 OR scriptPrice NEQ 8.25>
  <cfthrow message="Script storedproc failed: #scriptName# / #scriptPrice#">
</cfif>
<cfoutput>script storedproc ok#chr(10)#</cfoutput>

<cfoutput>
Summary:
  engine=mysql+pdo
  status=ok

All MySQL stored-proc checks passed.#chr(10)#
</cfoutput>
