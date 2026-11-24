<!--- vybe-test: cf/scopes/scope_access --->
<cfset variables.x = 100>
<cfset __checkNum(x, 100)>

<cfset url.id = "42">
<cfset __check(url.id, "42")>

<cfset form.user = "bob">
<cfset __check(form.user, "bob")>

<cfset session.token = "abc">
<cfset __check(session.token, "abc")>

<cfset application.title = "Infusion">
<cfset __check(application.title, "Infusion")>

<cfset request.trace = "ok">
<cfset __check(request.trace, "ok")>
