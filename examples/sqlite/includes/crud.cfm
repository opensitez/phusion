<!--- SELECT / UPDATE / DELETE with cfqueryparam + query helpers. --->

<!--- List active products --->
<cfquery name="products" datasource="demo">
  SELECT id, sku, name, price, active
  FROM products
  WHERE active = <cfqueryparam value="1" cfsqltype="cf_sql_integer">
  ORDER BY name
</cfquery>

<cfif queryRecordCount(products) NEQ 3>
  <cfthrow message="Expected 3 seeded products, got #queryRecordCount(products)#">
</cfif>

<cfoutput>Catalog (#products.recordCount# items):#chr(10)#</cfoutput>
<cfloop query="products">
  <cfoutput>  - #sku# #name# @ #numberFormat(price, "9.99")##chr(10)#</cfoutput>
</cfloop>

<!--- Lookup by sku --->
<cfset wantSku = "SKU-COF">
<cfquery name="coffee" datasource="demo">
  SELECT id, name, price
  FROM products
  WHERE sku = <cfqueryparam value="#wantSku#" cfsqltype="cf_sql_varchar">
</cfquery>
<cfif queryRecordCount(coffee) NEQ 1 OR compare(queryGetCell(coffee, "name", 1), "Coffee Beans") NEQ 0>
  <cfthrow message="Expected coffee lookup to return Coffee Beans">
</cfif>

<!--- UPDATE price --->
<cfquery datasource="demo">
  UPDATE products
  SET price = <cfqueryparam value="11.50" cfsqltype="cf_sql_decimal">
  WHERE sku = <cfqueryparam value="SKU-COF" cfsqltype="cf_sql_varchar">
</cfquery>

<cfquery name="coffeeAfter" datasource="demo">
  SELECT price FROM products
  WHERE sku = <cfqueryparam value="SKU-COF" cfsqltype="cf_sql_varchar">
</cfquery>
<cfif abs(queryGetCell(coffeeAfter, "price", 1) - 11.50) GT 0.001>
  <cfthrow message="Expected coffee price 11.50 after update">
</cfif>
<cfoutput>Updated #wantSku# price -> #queryGetCell(coffeeAfter, "price", 1)##chr(10)#</cfoutput>

<!--- Soft-delete (flag) then hard-delete demo row we insert --->
<cfquery datasource="demo">
  INSERT INTO products (sku, name, price, active)
  VALUES (
    <cfqueryparam value="SKU-TMP" cfsqltype="cf_sql_varchar">,
    <cfqueryparam value="Temporary" cfsqltype="cf_sql_varchar">,
    <cfqueryparam value="1.00" cfsqltype="cf_sql_decimal">,
    <cfqueryparam value="1" cfsqltype="cf_sql_integer">
  )
</cfquery>

<cfquery datasource="demo">
  UPDATE products
  SET active = <cfqueryparam value="0" cfsqltype="cf_sql_integer">
  WHERE sku = <cfqueryparam value="SKU-TMP" cfsqltype="cf_sql_varchar">
</cfquery>

<cfquery name="activeOnly" datasource="demo">
  SELECT sku FROM products
  WHERE active = <cfqueryparam value="1" cfsqltype="cf_sql_integer">
</cfquery>
<cfif queryRecordCount(activeOnly) NEQ 3>
  <cfthrow message="Expected 3 active products after soft-delete">
</cfif>

<cfquery datasource="demo">
  DELETE FROM products
  WHERE sku = <cfqueryparam value="SKU-TMP" cfsqltype="cf_sql_varchar">
</cfquery>

<cfquery name="allSkus" datasource="demo">
  SELECT sku FROM products ORDER BY sku
</cfquery>
<cfset skuList = arrayToList(queryColumnData(allSkus, "sku"), ",")>
<cfif compare(skuList, "SKU-COF,SKU-MUG,SKU-TEA") NEQ 0>
  <cfthrow message="Unexpected sku list after DELETE: #skuList#">
</cfif>
<cfoutput>CRUD ok; skus=#skuList##chr(10)#</cfoutput>
