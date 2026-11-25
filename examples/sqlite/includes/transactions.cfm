<!--- Nested order insert under cftransaction; rollback path. --->

<!--- Successful order --->
<cftransaction action="begin">
  <cfquery datasource="demo">
    INSERT INTO orders (customer, total)
    VALUES (
      <cfqueryparam value="Ada" cfsqltype="cf_sql_varchar">,
      <cfqueryparam value="0" cfsqltype="cf_sql_decimal">
    )
  </cfquery>

  <cfquery name="newOrder" datasource="demo">
    SELECT id FROM orders
    WHERE customer = <cfqueryparam value="Ada" cfsqltype="cf_sql_varchar">
    ORDER BY id DESC
    LIMIT 1
  </cfquery>
  <cfset orderId = queryGetCell(newOrder, "id", 1)>

  <cfquery name="tea" datasource="demo">
    SELECT id, price FROM products
    WHERE sku = <cfqueryparam value="SKU-TEA" cfsqltype="cf_sql_varchar">
  </cfquery>
  <cfquery name="mug" datasource="demo">
    SELECT id, price FROM products
    WHERE sku = <cfqueryparam value="SKU-MUG" cfsqltype="cf_sql_varchar">
  </cfquery>

  <cfset lineTotal = (queryGetCell(tea, "price", 1) * 2) + queryGetCell(mug, "price", 1)>

  <cfquery datasource="demo">
    INSERT INTO order_items (order_id, product_id, qty, unit_price)
    VALUES (
      <cfqueryparam value="#orderId#" cfsqltype="cf_sql_integer">,
      <cfqueryparam value="#queryGetCell(tea, 'id', 1)#" cfsqltype="cf_sql_integer">,
      <cfqueryparam value="2" cfsqltype="cf_sql_integer">,
      <cfqueryparam value="#queryGetCell(tea, 'price', 1)#" cfsqltype="cf_sql_decimal">
    )
  </cfquery>
  <cfquery datasource="demo">
    INSERT INTO order_items (order_id, product_id, qty, unit_price)
    VALUES (
      <cfqueryparam value="#orderId#" cfsqltype="cf_sql_integer">,
      <cfqueryparam value="#queryGetCell(mug, 'id', 1)#" cfsqltype="cf_sql_integer">,
      <cfqueryparam value="1" cfsqltype="cf_sql_integer">,
      <cfqueryparam value="#queryGetCell(mug, 'price', 1)#" cfsqltype="cf_sql_decimal">
    )
  </cfquery>

  <cfquery datasource="demo">
    UPDATE orders
    SET total = <cfqueryparam value="#lineTotal#" cfsqltype="cf_sql_decimal">
    WHERE id = <cfqueryparam value="#orderId#" cfsqltype="cf_sql_integer">
  </cfquery>
</cftransaction>
<cftransaction action="commit">
</cftransaction>

<cfquery name="adaOrder" datasource="demo">
  SELECT o.id, o.customer, o.total, COUNT(i.id) AS item_count
  FROM orders o
  JOIN order_items i ON i.order_id = o.id
  WHERE o.customer = <cfqueryparam value="Ada" cfsqltype="cf_sql_varchar">
  GROUP BY o.id, o.customer, o.total
</cfquery>
<cfif queryRecordCount(adaOrder) NEQ 1>
  <cfthrow message="Expected one Ada order after commit">
</cfif>
<cfif queryGetCell(adaOrder, "item_count", 1) NEQ 2>
  <cfthrow message="Expected 2 order lines">
</cfif>
<cfoutput>Order id=#queryGetCell(adaOrder, "id", 1)# for Ada total=#numberFormat(queryGetCell(adaOrder, "total", 1), "9.99")# lines=#queryGetCell(adaOrder, "item_count", 1)##chr(10)#</cfoutput>

<!--- Rollback path: begin, insert orphan customer, roll back --->
<cftransaction action="begin">
  <cfquery datasource="demo">
    INSERT INTO orders (customer, total)
    VALUES (
      <cfqueryparam value="SHOULD_ROLLBACK" cfsqltype="cf_sql_varchar">,
      <cfqueryparam value="99" cfsqltype="cf_sql_decimal">
    )
  </cfquery>
</cftransaction>
<cftransaction action="rollback">
</cftransaction>

<cfquery name="rolled" datasource="demo">
  SELECT id FROM orders
  WHERE customer = <cfqueryparam value="SHOULD_ROLLBACK" cfsqltype="cf_sql_varchar">
</cfquery>
<cfif queryRecordCount(rolled) NEQ 0>
  <cfthrow message="Expected rollback to remove SHOULD_ROLLBACK order">
</cfif>
<cfoutput>Transaction rollback ok#chr(10)#</cfoutput>

<!--- Aggregate report --->
<cfquery name="report" datasource="demo">
  SELECT p.name AS product, SUM(i.qty) AS units, SUM(i.qty * i.unit_price) AS revenue
  FROM order_items i
  JOIN products p ON p.id = i.product_id
  GROUP BY p.name
  ORDER BY revenue DESC
</cfquery>
<cfoutput>Revenue by product:#chr(10)#</cfoutput>
<cfloop query="report">
  <cfoutput>  #product#: #units# units, #numberFormat(revenue, "9.99")##chr(10)#</cfoutput>
</cfloop>
