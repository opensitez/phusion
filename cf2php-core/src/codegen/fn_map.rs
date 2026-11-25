/// Map a ColdFusion built-in function name and its PHP argument strings to a PHP expression.
///
/// Returns `None` when the function is not in the mapping table (caller should emit
/// an UNMAPPED comment and an E003 diagnostic).
pub fn map_function(name: &str, args: &[String]) -> Option<String> {
    let upper = name.to_uppercase();
    let result = match upper.as_str() {
        // ─── Array Functions ──────────────────────────────────────────────────
        "ARRAYNEW" => {
            // ArrayNew(1) → [] (n-dimensional beyond 1 is a stub)
            if args.get(0).map(|a| a.trim()) == Some("1") {
                "[]".to_string()
            } else {
                format!("/* ArrayNew({}) stub */ []", args.join(", "))
            }
        }
        "ARRAYAPPEND" => format!("array_push({}, {})", get(args, 0), get(args, 1)),
        "ARRAYPREPEND" => format!("array_unshift({}, {})", get(args, 0), get(args, 1)),
        "ARRAYLEN" | "ARRAYLENGTH" => format!("count({})", get(args, 0)),
        "ARRAYISEMPTY" => format!("empty({})", get(args, 0)),
        "ARRAYDELETEAT" => {
            // ArrayDeleteAt(a, i) → array_splice($a, $i-1, 1)
            format!("array_splice({}, {} - 1, 1)", get(args, 0), get(args, 1))
        }
        "ARRAYFIND" => format!("array_search({}, {})", get(args, 1), get(args, 0)),
        "ARRAYFINDNOCASE" => {
            format!(
                "/* ArrayFindNoCase stub */ array_search(strtolower({}), array_map('strtolower', {}))",
                get(args, 1),
                get(args, 0)
            )
        }
        "ARRAYSORT" => {
            format!(
                "/* ArraySort({}, {}, {}) stub — use usort() */ {}",
                get(args, 0),
                get(args, 1),
                get(args, 2),
                get(args, 0)
            )
        }
        "ARRAYTOLIST" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("implode({}, {})", delim, get(args, 0))
        }
        "ARRAYINSERTAT" => {
            format!(
                "array_splice({}, {} - 1, 0, [{}])",
                get(args, 0),
                get(args, 1),
                get(args, 2)
            )
        }
        "ARRAYSLICE" => format!("array_slice({}, {}, {})", get(args, 0), get(args, 1), get(args, 2)),
        "ARRAYCONTAINS" => format!("in_array({}, {})", get(args, 1), get(args, 0)),
        "ARRAYCLEAR" => format!("{} = []", get(args, 0)),
        "ARRAYAVG" => format!("(array_sum({}) / count({}))", get(args, 0), get(args, 0)),
        "ARRAYSUM" => format!("array_sum({})", get(args, 0)),
        "ARRAYMIN" => format!("min({})", get(args, 0)),
        "ARRAYMAX" => format!("max({})", get(args, 0)),
        "ARRAYREVERSE" => format!("array_reverse({})", get(args, 0)),

        // ─── String Functions ─────────────────────────────────────────────────
        "LEN" | "LENGTH" => format!("strlen({})", get(args, 0)),
        "LEFT" => format!("substr({}, 0, {})", get(args, 0), get(args, 1)),
        "RIGHT" => format!("substr({}, -{})", get(args, 0), get(args, 1)),
        "MID" => {
            // Mid(str, start, len) — CF is 1-based
            format!("substr({}, {} - 1, {})", get(args, 0), get(args, 1), get(args, 2))
        }
        "TRIM" => format!("trim({})", get(args, 0)),
        "LTRIM" => format!("ltrim({})", get(args, 0)),
        "RTRIM" => format!("rtrim({})", get(args, 0)),
        "UCASE" => format!("strtoupper({})", get(args, 0)),
        "LCASE" => format!("strtolower({})", get(args, 0)),
        "FIND" => {
            // Find(sub, str, start) — CF is 1-based, returns 0 if not found
            if args.len() > 2 {
                format!("(strpos({}, {}, {} - 1) + 1) ?: 0", get(args, 1), get(args, 0), get(args, 2))
            } else {
                format!("(strpos({}, {}) + 1) ?: 0", get(args, 1), get(args, 0))
            }
        }
        "FINDNOCASE" => {
            if args.len() > 2 {
                format!("(stripos({}, {}, {} - 1) + 1) ?: 0", get(args, 1), get(args, 0), get(args, 2))
            } else {
                format!("(stripos({}, {}) + 1) ?: 0", get(args, 1), get(args, 0))
            }
        }
        "REPLACE" => format!("str_replace({}, {}, {})", get(args, 1), get(args, 2), get(args, 0)),
        "REPLACENOCASE" => format!("str_ireplace({}, {}, {})", get(args, 1), get(args, 2), get(args, 0)),
        "REPLACELIST" => format!("strtr({}, {})", get(args, 0), get(args, 1)),
        "REFIND" | "REFINDNOCASE" => {
            let flags = if upper == "REFINDNOCASE" { "i" } else { "" };
            format!("preg_match('/' . {} . '/{}', {})", get(args, 0), flags, get(args, 1))
        }
        "REREPLACE" | "REREPLACENOCASE" => {
            let flags = if upper == "REREPLACENOCASE" { "i" } else { "" };
            format!("preg_replace('/' . {} . '/{}', {}, {})", get(args, 0), flags, get(args, 1), get(args, 2))
        }
        "REVERSE" => format!("strrev({})", get(args, 0)),
        "REPEATSTRING" => format!("str_repeat({}, {})", get(args, 0), get(args, 1)),
        "STRIPCR" => format!("str_replace(\"\\r\", \"\", {})", get(args, 0)),
        "HTMLEDITFORMAT" => format!("htmlspecialchars({})", get(args, 0)),
        "HTMLCODEFORMAT" => format!("'<pre>' . htmlspecialchars({}) . '</pre>'", get(args, 0)),
        "URLENCODEDFORMAT" | "URLENCODE" => format!("urlencode({})", get(args, 0)),
        "ASC" => format!("ord({})", get(args, 0)),
        "CHR" => format!("chr({})", get(args, 0)),
        "COMPARE" => format!("strcmp({}, {})", get(args, 0), get(args, 1)),
        "COMPARENOCASE" => format!("strcasecmp({}, {})", get(args, 0), get(args, 1)),
        "PARAGRAPHFORMAT" => format!("nl2br({})", get(args, 0)),
        "WRAP" => format!("wordwrap({}, {}, PHP_EOL, true)", get(args, 0), get(args, 1)),
        "TOSTRING" | "CSTR" => format!("strval({})", get(args, 0)),
        "STRINGLEN" => format!("strlen({})", get(args, 0)),
        "NUMBERFORMAT" => format!("number_format({}) /* mask stub */", get(args, 0)),
        "DOLLARFORMAT" => format!("'$' . number_format({}, 2)", get(args, 0)),
        "DECIMALFORMAT" => format!("number_format({}, 2)", get(args, 0)),
        "FORMATBASEN" => format!("base_convert({}, 10, {})", get(args, 0), get(args, 1)),
        "INPUTBASEN" => format!("base_convert({}, {}, 10)", get(args, 0), get(args, 1)),
        "JSFORMAT" | "JSSTRINGFORMAT" => format!("addslashes({})", get(args, 0)),

        // ─── Number Functions ─────────────────────────────────────────────────
        "ABS" => format!("abs({})", get(args, 0)),
        "CEILING" => format!("ceil({})", get(args, 0)),
        "FLOOR" => format!("floor({})", get(args, 0)),
        "ROUND" => {
            if args.len() > 1 {
                format!("round({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("round({})", get(args, 0))
            }
        }
        "INT" | "FIX" => format!("intval({})", get(args, 0)),
        "SQR" | "SQRT" => format!("sqrt({})", get(args, 0)),
        "LOG" => format!("log({})", get(args, 0)),
        "LOG10" => format!("log10({})", get(args, 0)),
        "EXP" => format!("exp({})", get(args, 0)),
        "MAX" => format!("max({}, {})", get(args, 0), get(args, 1)),
        "MIN" => format!("min({}, {})", get(args, 0), get(args, 1)),
        "PI" => "M_PI".to_string(),
        "RAND" | "RND" => {
            if args.len() >= 2 {
                format!("rand({}, {})", get(args, 0), get(args, 1))
            } else {
                "rand()".to_string()
            }
        }
        "RANDOMIZE" => format!("srand({})", get(args, 0)),
        "VAL" => format!("floatval({})", get(args, 0)),
        "SIN" => format!("sin({})", get(args, 0)),
        "COS" => format!("cos({})", get(args, 0)),
        "TAN" => format!("tan({})", get(args, 0)),
        "ATAN" | "ATN" => format!("atan({})", get(args, 0)),
        "BITAND" => format!("({} & {})", get(args, 0), get(args, 1)),
        "BITOR" => format!("({} | {})", get(args, 0), get(args, 1)),
        "BITXOR" => format!("({} ^ {})", get(args, 0), get(args, 1)),
        "BITNOT" => format!("(~{})", get(args, 0)),
        "BITSHIFTLEFT" => format!("({} << {})", get(args, 0), get(args, 1)),
        "BITSHIFTRIGHT" => format!("({} >> {})", get(args, 0), get(args, 1)),

        // ─── Date Functions ───────────────────────────────────────────────────
        "NOW" => "new \\DateTime()".to_string(),
        "DATE" => "date('Y-m-d')".to_string(),
        "TIME" => "date('H:i:s')".to_string(),
        "YEAR" => format!("(int)(new \\DateTime({}))->format('Y')", get(args, 0)),
        "MONTH" => format!("(int)(new \\DateTime({}))->format('m')", get(args, 0)),
        "DAY" => format!("(int)(new \\DateTime({}))->format('d')", get(args, 0)),
        "HOUR" => format!("(int)(new \\DateTime({}))->format('H')", get(args, 0)),
        "MINUTE" => format!("(int)(new \\DateTime({}))->format('i')", get(args, 0)),
        "SECOND" => format!("(int)(new \\DateTime({}))->format('s')", get(args, 0)),
        "DATEADD" => format!("/* DateAdd stub */ date_add(new \\DateTime({}), new \\DateInterval('P1D'))", get(args, 2)),
        "DATEDIFF" => format!("/* DateDiff stub */ (new \\DateTime({}))->diff(new \\DateTime({}))", get(args, 1), get(args, 2)),
        "DATEFORMAT" => format!("/* DateFormat mask stub */ (new \\DateTime({}))->format('Y-m-d')", get(args, 0)),
        "TIMEFORMAT" => format!("/* TimeFormat mask stub */ (new \\DateTime({}))->format('H:i:s')", get(args, 0)),
        "ISDATE" => format!("/* IsDate stub */ (strtotime({}) !== false)", get(args, 0)),
        "PARSEDATETIME" | "CREATEDATETIME" => format!("new \\DateTime({})", get(args, 0)),
        "CREATEDATE" => format!("new \\DateTime('{}-{}-{}')", get(args, 0), get(args, 1), get(args, 2)),
        "CREATETIMESPAN" => {
            // CreateTimeSpan(days, hours, minutes, seconds) → seconds
            format!(
                "({} * 86400 + {} * 3600 + {} * 60 + {})",
                get(args, 0), get(args, 1), get(args, 2), get(args, 3)
            )
        }

        // ─── List Functions ───────────────────────────────────────────────────
        "LISTAPPEND" => {
            let delim = if args.len() > 2 { get(args, 2) } else { "\",\"".to_string() };
            format!("implode({1}, array_merge(explode({1}, {0}), [{2}]))", get(args, 0), delim, get(args, 1))
        }
        "LISTLEN" | "LISTLENGTH" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("count(explode({}, {}))", delim, get(args, 0))
        }
        "LISTGETAT" => {
            let delim = if args.len() > 2 { get(args, 2) } else { "\",\"".to_string() };
            // CF is 1-based
            format!("explode({}, {})[{} - 1]", delim, get(args, 0), get(args, 1))
        }
        "LISTFIND" => {
            let delim = if args.len() > 2 { get(args, 2) } else { "\",\"".to_string() };
            format!("(array_search({}, explode({}, {})) + 1) ?: 0", get(args, 1), delim, get(args, 0))
        }
        "LISTTOARRAY" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("explode({}, {})", delim, get(args, 0))
        }
        "LISTFIRST" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("explode({}, {})[0]", delim, get(args, 0))
        }
        "LISTLAST" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("end(explode({}, {}))", delim, get(args, 0))
        }
        "LISTREST" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("implode({1}, array_slice(explode({1}, {0}), 1))", get(args, 0), delim)
        }
        "LISTCHANGEDELIMS" => {
            format!("str_replace({}, {}, {})", get(args, 1), get(args, 2), get(args, 0))
        }
        "LISTREMOVEDUPLICATES" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("implode({1}, array_unique(explode({1}, {0})))", get(args, 0), delim)
        }

        // ─── Struct Functions ─────────────────────────────────────────────────
        "STRUCTNEW" => "[]".to_string(),
        "STRUCTINSERT" => format!("{0}[{1}] = {2}", get(args, 0), get(args, 1), get(args, 2)),
        "STRUCTDELETE" => format!("unset({0}[{1}])", get(args, 0), get(args, 1)),
        "STRUCTFIND" => format!("{0}[{1}]", get(args, 0), get(args, 1)),
        "STRUCTKEYEXISTS" | "STRUCTHASKEY" => format!("isset({0}[{1}])", get(args, 0), get(args, 1)),
        "STRUCTKEYLIST" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("implode({}, array_keys({}))", delim, get(args, 0))
        }
        "STRUCTKEYARRAY" => format!("array_keys({})", get(args, 0)),
        "STRUCTCOUNT" => format!("count({})", get(args, 0)),
        "STRUCTCOPY" => format!("{} /* shallow copy */", get(args, 0)),
        "STRUCTISEMPTY" => format!("empty({})", get(args, 0)),
        "STRUCTUPDATE" => format!("{0}[{1}] = {2}", get(args, 0), get(args, 1), get(args, 2)),
        "STRUCTAPPEND" => format!("array_merge({}, {})", get(args, 0), get(args, 1)),
        "DUPLICATE" => format!("unserialize(serialize({})) /* deep copy */", get(args, 0)),

        // ─── Type-Check Functions ─────────────────────────────────────────────
        "ISARRAY" => format!("is_array({})", get(args, 0)),
        "ISSTRUCT" => format!("is_array({})", get(args, 0)),
        "ISNUMERIC" => format!("is_numeric({})", get(args, 0)),
        "ISBOOLEAN" => format!("is_bool({}) /* CF boolean stub */", get(args, 0)),
        "ISSIMPLEVALUE" => format!("(!is_array({}) && !is_object({}))", get(args, 0), get(args, 0)),
        "ISDEFINED" => {
            let arg = get(args, 0);
            let trimmed = arg.trim();
            if (trimmed.starts_with('"') && trimmed.ends_with('"'))
                || (trimmed.starts_with('\'') && trimmed.ends_with('\''))
            {
                let var_name = &trimmed[1..trimmed.len() - 1];
                if var_name.contains('.') {
                    let mut parts = var_name.split('.');
                    let root = parts.next().unwrap_or("");
                    let rest: String = parts.map(|p| format!("['{}']", p)).collect();
                    format!("isset(${}{})", root, rest)
                } else {
                    format!("isset(${})", var_name)
                }
            } else {
                format!("isset(${{{}}})", arg)
            }
        }
        "ISNULL" => format!("is_null({})", get(args, 0)),
        "ISOBJECT" => format!("is_object({})", get(args, 0)),
        "ISQUERY" => format!("is_array({}) /* IsQuery stub */", get(args, 0)),
        "ISCUSTOMFUNCTION" => format!("is_callable({})", get(args, 0)),
        "TYPEOF" => format!("gettype({})", get(args, 0)),
        "ISINSTANCE" | "ISINSTANCEOF" => format!("({} instanceof {})", get(args, 0), get(args, 1)),

        // ─── Utility Functions ────────────────────────────────────────────────
        "WRITELOG" => format!("error_log({})", get(args, 0)),
        "WRITEOUTPUT" => format!("echo {}", get(args, 0)),
        "SERIALIZEJSON" => format!("json_encode({})", get(args, 0)),
        "DESERIALIZEJSON" => format!("json_decode({}, true)", get(args, 0)),
        "TOBASE64" => format!("base64_encode({})", get(args, 0)),
        "TOBINARY" => format!("base64_decode({})", get(args, 0)),
        "HASH" => format!("hash({}, {})", get(args, 1), get(args, 0)),
        "ENCRYPT" | "DECRYPT" => format!("/* {} stub — use openssl_encrypt/decrypt */ null", upper),
        "GENERATETOKEN" => "bin2hex(random_bytes(32))".to_string(),
        "SLEEP" => format!("usleep({} * 1000)", get(args, 0)),
        "GETMETRICDATA" | "GETAPPLICATIONSETTINGS" => {
            format!("/* {} — no PHP equivalent */ []", upper)
        }

        // Not found
        _ => return None,
    };

    Some(result)
}

/// Returns true when `name` is a known CF built-in function that has no PHP mapping.
pub fn is_known_unmapped_builtin(name: &str) -> bool {
    matches!(
        name.to_uppercase().as_str(),
        "SPANEXCLUDING"
            | "SPANINCLUDING"
            | "GETTOKEN"
            | "DAYOFWEEK"
            | "DAYOFYEAR"
            | "WEEKOFYEAR"
            | "GETTIMEZONEINFO"
            | "DATEPART"
            | "LISTPREPEND"
            | "LISTSETAT"
            | "LISTDELETEAT"
            | "LISTFINDNOCASE"
            | "LISTCONTAINS"
            | "LISTSORT"
            | "LISTVALUECOUNT"
            | "STRUCTFINDKEY"
            | "STRUCTFINDVALUE"
    )
}

/// Get the nth argument string, returning `"null"` if out of bounds.
fn get(args: &[String], i: usize) -> String {
    args.get(i).cloned().unwrap_or_else(|| "null".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn array_append() {
        let r = map_function("ArrayAppend", &["$arr".to_string(), "$val".to_string()]);
        assert_eq!(r, Some("array_push($arr, $val)".to_string()));
    }

    #[test]
    fn array_len() {
        let r = map_function("ArrayLen", &["$arr".to_string()]);
        assert_eq!(r, Some("count($arr)".to_string()));
    }

    #[test]
    fn ucase() {
        let r = map_function("UCase", &["$s".to_string()]);
        assert_eq!(r, Some("strtoupper($s)".to_string()));
    }

    #[test]
    fn mid_1based() {
        let r = map_function("Mid", &["$s".to_string(), "3".to_string(), "5".to_string()]);
        assert_eq!(r, Some("substr($s, 3 - 1, 5)".to_string()));
    }

    #[test]
    fn unmapped_returns_none() {
        assert!(map_function("SomeObscureFunction", &[]).is_none());
    }

    #[test]
    fn determinism() {
        let args = vec!["$a".to_string(), "$b".to_string()];
        assert_eq!(map_function("Max", &args), map_function("Max", &args));
    }

    #[test]
    fn case_insensitive() {
        let args = vec!["$arr".to_string()];
        assert_eq!(map_function("arraylen", &args), map_function("ARRAYLEN", &args));
    }
}
