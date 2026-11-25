<!--- Seed catalog with parameterized inserts. --->
<cfquery datasource="demo">
  DELETE FROM order_items
</cfquery>
<cfquery datasource="demo">
  DELETE FROM orders
</cfquery>
<cfquery datasource="demo">
  DELETE FROM products
</cfquery>

<cfset catalog = [
  { sku = "SKU-TEA", name = "Green Tea", price = 4.50 },
  { sku = "SKU-COF", name = "Coffee Beans", price = 12.00 },
  { sku = "SKU-MUG", name = "Ceramic Mug", price = 8.25 }
]>

<cfloop array="#catalog#" index="item">
  <cfquery datasource="demo">
    INSERT INTO products (sku, name, price, active)
    VALUES (
      <cfqueryparam value="#item.sku#" cfsqltype="cf_sql_varchar">,
      <cfqueryparam value="#item.name#" cfsqltype="cf_sql_varchar">,
      <cfqueryparam value="#item.price#" cfsqltype="cf_sql_decimal">,
      <cfqueryparam value="1" cfsqltype="cf_sql_integer">
    )
  </cfquery>
</cfloop>
