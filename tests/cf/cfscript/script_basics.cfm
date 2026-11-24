<!--- vybe-test: cf/cfscript/script_basics --->
<cfscript>
var total = 0;
for (var i = 1; i <= 5; i++) {
    total += i;
}
__checkNum(total, 15);

function fib(n) {
    if (n <= 1) {
        return n;
    }
    return fib(n - 1) + fib(n - 2);
}

__checkNum(fib(7), 13);

var day = 2;
var label = "";
switch (day) {
    case 1:
        label = "Mon";
        break;
    case 2:
        label = "Tue";
        break;
    default:
        label = "Other";
}
__check(label, "Tue");
</cfscript>
