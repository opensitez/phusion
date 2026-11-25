<!--- result struct, list params, Query-of-Queries, dbinfo, queryExecute --->

<!--- result= metadata --->
<cfquery name="teaRow" datasource="demo" result="teaMeta">
  SELECT id, sku, price FROM products
  WHERE sku = <cfqueryparam value="SKU-TEA" cfsqltype="cf_sql_varchar">
</cfquery>
<cfif teaMeta.recordcount NEQ 1 OR NOT listFindNoCase(teaMeta.columnlist, "sku")>
  <cfthrow message="Expected teaMeta result struct with recordcount/columnlist">
</cfif>
<cfoutput>result.sqlparameters=#arrayLen(teaMeta.sqlparameters)#; generatedkey empty or set ok#chr(10)#</cfoutput>

<!--- list="true" expands to IN (?,?,?) --->
<cfset skuFilter = "SKU-TEA,SKU-MUG">
<cfquery name="filtered" datasource="demo">
  SELECT sku, price FROM products
  WHERE sku IN (
    <cfqueryparam value="#skuFilter#" cfsqltype="cf_sql_varchar" list="true" separator=",">
  )
  ORDER BY sku
</cfquery>
<cfif queryRecordCount(filtered) NEQ 2>
  <cfthrow message="Expected list param to match 2 skus, got #queryRecordCount(filtered)#">
</cfif>

<!--- Query of Queries --->
<cfquery name="qoq" dbtype="query">
  SELECT sku, price
  FROM filtered
  WHERE sku = <cfqueryparam value="SKU-TEA" cfsqltype="cf_sql_varchar">
</cfquery>
<cfif queryRecordCount(qoq) NEQ 1 OR compare(queryGetCell(qoq, "sku", 1), "SKU-TEA") NEQ 0>
  <cfthrow message="Expected QoQ to select SKU-TEA from filtered">
</cfif>
<cfoutput>QoQ ok: #queryGetCell(qoq, "sku", 1)##chr(10)#</cfoutput>

<!--- maxrows --->
<cfquery name="limited" datasource="demo" maxrows="2">
  SELECT sku FROM products ORDER BY sku
</cfquery>
<cfif queryRecordCount(limited) NEQ 2>
  <cfthrow message="Expected maxrows=2, got #queryRecordCount(limited)#">
</cfif>

<!--- cachedWithin: second hit should report result.cached=true --->
<cfquery name="cachedQ" datasource="demo" result="cacheMeta1" cachedwithin="#CreateTimeSpan(0,0,5,0)#">
  SELECT sku FROM products WHERE sku = <cfqueryparam value="SKU-MUG" cfsqltype="cf_sql_varchar">
</cfquery>
<cfquery name="cachedQ2" datasource="demo" result="cacheMeta2" cachedwithin="#CreateTimeSpan(0,0,5,0)#">
  SELECT sku FROM products WHERE sku = <cfqueryparam value="SKU-MUG" cfsqltype="cf_sql_varchar">
</cfquery>
<cfif cacheMeta2.cached NEQ true AND cacheMeta2.cached NEQ "true" AND cacheMeta2.cached NEQ 1>
  <cfthrow message="Expected second cachedWithin query to hit cache">
</cfif>
<cfoutput>query cache ok cached=#cacheMeta2.cached##chr(10)#</cfoutput>

<!--- Multi-statement batch: CF keeps the first result set (driver permitting). --->
<cfquery name="batchFirst" datasource="demo" result="batchMeta">
  SELECT sku AS first_col FROM products WHERE sku = 'SKU-TEA';
  SELECT sku AS second_col FROM products WHERE sku = 'SKU-MUG';
</cfquery>
<cfif NOT listFindNoCase(batchMeta.columnlist, "first_col")>
  <cfthrow message="Expected first resultset columns from batch cfquery">
</cfif>
<cfif listFindNoCase(batchMeta.columnlist, "second_col")>
  <cfthrow message="Batch cfquery must not expose second resultset columns">
</cfif>
<cfoutput>batch first-resultset ok#chr(10)#</cfoutput>

<!--- cfdbinfo (sqlite tables) --->
<cfdbinfo datasource="demo" name="tables" type="tables">
<cfif queryRecordCount(tables) LT 1>
  <cfthrow message="Expected cfdbinfo tables to return at least one row">
</cfif>
<cfoutput>cfdbinfo tables=#queryRecordCount(tables)##chr(10)#</cfoutput>

<!--- script queryExecute / dbinfo / query block --->
<cfscript>
  qe = queryExecute(
    "SELECT COUNT(*) AS c FROM products WHERE active = ?",
    [ { value=1, cfsqltype="cf_sql_integer" } ],
    { datasource="demo" }
  );
  dbinfo name="scriptTables" type="tables" datasource="demo";
  query name="scriptQ" datasource="demo" {
    SELECT sku FROM products WHERE sku = 'SKU-MUG'
  }
</cfscript>
<cfif queryGetCell(qe, "c", 1) NEQ 3>
  <cfthrow message="Expected queryExecute count 3, got #queryGetCell(qe, 'c', 1)#">
</cfif>
<cfif queryRecordCount(scriptTables) LT 1>
  <cfthrow message="Expected script dbinfo tables">
</cfif>
<cfif compare(queryGetCell(scriptQ, "sku", 1), "SKU-MUG") NEQ 0>
  <cfthrow message="Expected script query block SKU-MUG">
</cfif>
<cfoutput>queryExecute/script db tags ok#chr(10)#</cfoutput>
