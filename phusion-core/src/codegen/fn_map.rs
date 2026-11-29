/// Map a ColdFusion built-in function name and its PHP argument strings to a PHP expression.
///
/// Returns `None` when the function is not in the mapping table (caller should emit
/// an UNMAPPED comment and an E003 diagnostic).
pub fn map_function(name: &str, args: &[String]) -> Option<String> {
    let upper = name.to_uppercase();
    let result = match upper.as_str() {
        // ─── Array Functions ──────────────────────────────────────────────────
        "ARRAYNEW" => {
            if args.is_empty() || args[0] == "1" {
                "new \\ArrayObject()".to_string()
            } else {
                format!("\\Cf\\array_new({})", get(args, 0))
            }
        }
        "ARRAYAPPEND" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\array_append({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\array_append({}, {})", get(args, 0), get(args, 1))
            }
        }
        "ARRAYPREPEND" => format!("\\Cf\\array_prepend({}, {})", get(args, 0), get(args, 1)),
        "ARRAYLEN" | "ARRAYLENGTH" => format!("\\Cf\\array_len({})", get(args, 0)),
        "ARRAYISEMPTY" => format!("(count({}) === 0)", get(args, 0)),
        "ARRAYDELETEAT" => {
            format!(
                "\\Cf\\array_delete_at({}, {})",
                get(args, 0),
                php_zero_based_list_offset(&get(args, 1))
            )
        }
        "ARRAYDELETE" => format!("\\Cf\\array_delete({}, {})", get(args, 0), get(args, 1)),
        "ARRAYDELETENOCASE" => {
            format!("\\Cf\\array_delete({}, {}, true)", get(args, 0), get(args, 1))
        }
        // CF 1-based position; 0 when missing.
        "ARRAYFIND" => format!(
            "((($i = array_search({}, \\Cf\\Value::toArray({}), true)) === false) ? 0 : $i + 1)",
            get(args, 1),
            get(args, 0)
        ),
        "ARRAYFINDNOCASE" => format!(
            "((($i = array_search(strtolower({}), array_map('strtolower', \\Cf\\Value::toArray({})))) === false) ? 0 : $i + 1)",
            get(args, 1),
            get(args, 0)
        ),
        "ARRAYSORT" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\array_sort({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() > 1 {
                format!("\\Cf\\array_sort({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\array_sort({})", get(args, 0))
            }
        }
        "ARRAYTOLIST" => {
            let delim = if args.len() > 1 {
                get(args, 1)
            } else {
                "\",\"".to_string()
            };
            format!("implode({}, \\Cf\\Value::toArray({}))", delim, get(args, 0))
        }
        "ARRAYINSERTAT" => {
            format!(
                "\\Cf\\array_insert_at({}, {}, {})",
                get(args, 0),
                php_zero_based_list_offset(&get(args, 1)),
                get(args, 2)
            )
        }
        "ARRAYSLICE" => {
            // CF offset is 1-based; length stays a count. Fold offset only.
            if args.len() > 2 {
                format!(
                    "\\Cf\\array_slice({}, {}, {})",
                    get(args, 0),
                    php_zero_based_list_offset(&get(args, 1)),
                    get(args, 2)
                )
            } else {
                format!(
                    "\\Cf\\array_slice({}, {})",
                    get(args, 0),
                    php_zero_based_list_offset(&get(args, 1))
                )
            }
        }
        "ARRAYCONTAINS" => format!(
            "in_array({}, \\Cf\\Value::toArray({}), true)",
            get(args, 1),
            get(args, 0)
        ),
        "ARRAYCONTAINSNOCASE" => {
            format!("\\Cf\\array_contains_nocase({}, {})", get(args, 0), get(args, 1))
        }
        "ARRAYCLEAR" => format!("{} = new \\ArrayObject([])", get(args, 0)),
        "ARRAYAVG" => format!(
            "(array_sum(\\Cf\\Value::toArray({0})) / count({0}))",
            get(args, 0)
        ),
        "ARRAYSUM" => format!("array_sum(\\Cf\\Value::toArray({}))", get(args, 0)),
        "ARRAYMIN" => format!("min(\\Cf\\Value::toArray({}))", get(args, 0)),
        "ARRAYMAX" => format!("max(\\Cf\\Value::toArray({}))", get(args, 0)),
        "ARRAYREVERSE" => format!(
            "new \\ArrayObject(array_reverse(\\Cf\\Value::toArray({})))",
            get(args, 0)
        ),
        "ARRAYRESIZE" => format!("\\Cf\\array_resize({}, {})", get(args, 0), get(args, 1)),
        "ARRAYSET" => {
            // ArraySet(array, start, end, value) — inclusive CF 1-based range → PHP 0-based
            format!(
                "\\Cf\\array_set({}, {}, {}, {})",
                get(args, 0),
                php_zero_based_list_offset(&get(args, 1)),
                php_zero_based_list_offset(&get(args, 2)),
                get(args, 3)
            )
        }
        "ARRAYSWAP" => {
            format!(
                "\\Cf\\array_swap({}, {}, {})",
                get(args, 0),
                php_zero_based_list_offset(&get(args, 1)),
                php_zero_based_list_offset(&get(args, 2))
            )
        }
        "ARRAYEACH" => format!("\\Cf\\array_each({}, {})", get(args, 0), get(args, 1)),
        "ARRAYMAP" => format!("\\Cf\\array_map({}, {})", get(args, 0), get(args, 1)),
        "ARRAYFILTER" => format!("\\Cf\\array_filter({}, {})", get(args, 0), get(args, 1)),
        "ARRAYREDUCE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\array_reduce({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\array_reduce({}, {})", get(args, 0), get(args, 1))
            }
        }
        "ARRAYEVERY" => format!("\\Cf\\array_every({}, {})", get(args, 0), get(args, 1)),
        "ARRAYSOME" => format!("\\Cf\\array_some({}, {})", get(args, 0), get(args, 1)),

        // ─── String Functions ─────────────────────────────────────────────────
        "LEN" | "LENGTH" => format!("\\Cf\\len({})", get(args, 0)),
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
            if args.len() > 2 {
                format!(
                    "\\Cf\\find({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\find({}, {})", get(args, 0), get(args, 1))
            }
        }
        "FINDNOCASE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\find_nocase({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\find_nocase({}, {})", get(args, 0), get(args, 1))
            }
        }
        "FINDONEOF" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\find_oneof({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\find_oneof({}, {})", get(args, 0), get(args, 1))
            }
        }
        "REPLACE" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\replace({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "\\Cf\\replace({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "REPLACENOCASE" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\replace_nocase({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "\\Cf\\replace_nocase({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "REPLACELIST" => {
            format!(
                "\\Cf\\replace_list({}, {}, {})",
                get(args, 0),
                get(args, 1),
                get(args, 2)
            )
        }
        "REFIND" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\refind({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\refind({}, {})", get(args, 0), get(args, 1))
            }
        }
        "REFINDNOCASE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\refind({}, {}, {}, true)",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\refind({}, {}, 1, true)", get(args, 0), get(args, 1))
            }
        }
        "REREPLACE" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\rereplace({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "\\Cf\\rereplace({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "REREPLACENOCASE" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\rereplace({}, {}, {}, {}, true)",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "\\Cf\\rereplace({}, {}, {}, 'all', true)",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "REMATCH" => format!("\\Cf\\rematch({}, {})", get(args, 0), get(args, 1)),
        "REMATCHNOCASE" => format!("\\Cf\\rematch({}, {}, true)", get(args, 0), get(args, 1)),
        "SPANEXCLUDING" => format!("\\Cf\\span_excluding({}, {})", get(args, 0), get(args, 1)),
        "SPANINCLUDING" => format!("\\Cf\\span_including({}, {})", get(args, 0), get(args, 1)),
        "REVERSE" => format!("strrev({})", get(args, 0)),
        "REPEATSTRING" => format!("str_repeat({}, {})", get(args, 0), get(args, 1)),
        "STRIPCR" => format!("str_replace(\"\\r\", \"\", {})", get(args, 0)),
        // ENT_COMPAT: escape & < > " but leave apostrophe alone (Adobe CF).
        "HTMLEDITFORMAT" => format!("htmlspecialchars({}, ENT_COMPAT)", get(args, 0)),
        "HTMLCODEFORMAT" => {
            format!("'<pre>' . htmlspecialchars({}, ENT_COMPAT) . '</pre>'", get(args, 0))
        }
        // CF urlEncodedFormat uses %20 for spaces (RFC 3986), not '+'.
        "URLENCODEDFORMAT" | "URLENCODE" => format!("rawurlencode({})", get(args, 0)),
        "ASC" => format!("ord({})", get(args, 0)),
        "CHR" => format!("\\Cf\\chr_cf({})", get(args, 0)),
        "COMPARE" => format!("strcmp({}, {})", get(args, 0), get(args, 1)),
        "COMPARENOCASE" => format!("strcasecmp({}, {})", get(args, 0), get(args, 1)),
        "PARAGRAPHFORMAT" => format!("nl2br({})", get(args, 0)),
        "WRAP" => format!("wordwrap({}, {}, PHP_EOL, true)", get(args, 0), get(args, 1)),
        "TOSTRING" | "CSTR" => format!("strval({})", get(args, 0)),
        "STRINGLEN" => format!("strlen({})", get(args, 0)),
        "NUMBERFORMAT" => {
            if args.len() > 1 {
                format!("\\Cf\\number_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\number_format({})", get(args, 0))
            }
        }
        "YESNOFORMAT" => format!("\\Cf\\yes_no_format({})", get(args, 0)),
        "TRUEFALSEFORMAT" => format!("\\Cf\\true_false_format({})", get(args, 0)),
        "DECIMALFORMAT" => format!("number_format({}, 2)", get(args, 0)),
        "PRECISIONEVALUATE" => format!("\\Cf\\precision_evaluate({})", get(args, 0)),
        "ISVALID" => format!("\\Cf\\is_valid({}, {})", get(args, 0), get(args, 1)),
        // Adobe CREATEUUID is 35 chars: 8-4-4-16 (not RFC 4122 36-char UUID).
        "CREATEUUID" => "strtoupper(sprintf('%04X%04X-%04X-%04X-%04X%04X%04X%04X', random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0xffff)))".to_string(),
        "GETBASETAGLIST" => "\\Cf\\get_base_tag_list()".to_string(),
        "GETBASETAGDATA" => format!("\\Cf\\get_base_tag_data({})", args.join(", ")),
        "GETTEMPDIRECTORY" => "\\Cf\\get_temp_directory()".to_string(),
        "EXPANDPATH" => format!("\\Cf\\expand_path({})", get(args, 0)),
        "GETFILEFROMPATH" => format!("\\Cf\\get_file_from_path({})", get(args, 0)),
        "GETDIRECTORYFROMPATH" => format!("\\Cf\\get_directory_from_path({})", get(args, 0)),
        "FILEWRITE" => {
            if args.len() >= 3 {
                format!(
                    "\\Cf\\file_write({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\file_write({}, {})", get(args, 0), get(args, 1))
            }
        }
        "FILEAPPEND" => {
            if args.len() >= 3 {
                format!(
                    "\\Cf\\file_append({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\file_append({}, {})", get(args, 0), get(args, 1))
            }
        }
        "FILEREAD" => {
            if args.len() >= 2 {
                format!("\\Cf\\file_read({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\file_read({})", get(args, 0))
            }
        }
        "FILEREADBINARY" => format!("new \\Cf\\Binary(\\Cf\\file_read_binary({}))", get(args, 0)),
        "FILEEXISTS" => format!("\\Cf\\file_exists_cf({})", get(args, 0)),
        "FILEDELETE" => format!("\\Cf\\file_delete({})", get(args, 0)),
        "FILECOPY" => format!("\\Cf\\file_copy({}, {})", get(args, 0), get(args, 1)),
        "FILEMOVE" | "FILERENAME" => {
            format!("\\Cf\\file_move({}, {})", get(args, 0), get(args, 1))
        }
        "FILEINFO" | "GETFILEINFO" => format!("\\Cf\\file_info({})", get(args, 0)),
        "FILEUPLOAD" | "FILEUPLOADALL" => {
            let param_names = builtin_param_names(&upper).unwrap();
            let mut named: Vec<_> = param_names
                .iter()
                .zip(args)
                .filter(|(_, value)| value.as_str() != "null")
                .map(|(param, value)| format!("{}: {}", param, value))
                .collect();
            let single = upper == "FILEUPLOAD";
            if single && args.get(1).is_none_or(|field| field == "null") {
                named.push("filefield: null".to_string());
            }
            let strict_index = if single { 4 } else { 3 };
            if args.get(strict_index).is_none_or(|strict| strict == "null") {
                named.push("strict: true".to_string());
            }
            let helper = if single { "file_upload" } else { "file_upload_all" };
            format!("\\Cf\\{}({})", helper, named.join(", "))
        }
        "DIRECTORYEXISTS" => format!("\\Cf\\directory_exists({})", get(args, 0)),
        "DIRECTORYCREATE" => {
            if args.len() >= 2 {
                format!(
                    "\\Cf\\directory_create({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\directory_create({})", get(args, 0))
            }
        }
        "DIRECTORYDELETE" => {
            if args.len() >= 2 {
                format!(
                    "\\Cf\\directory_delete({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\directory_delete({})", get(args, 0))
            }
        }
        "DIRECTORYRENAME" => format!("\\Cf\\directory_rename({}, {})", get(args, 0), get(args, 1)),
        "DIRECTORYCOPY" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\directory_copy({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\directory_copy({}, {})", get(args, 0), get(args, 1))
            }
        }
        "FILESETACCESSMODE" => {
            format!("\\Cf\\file_set_access_mode({}, {})", get(args, 0), get(args, 1))
        }
        "FILESETATTRIBUTE" => {
            format!("\\Cf\\file_set_attribute({}, {})", get(args, 0), get(args, 1))
        }
        "FILESETLASTMODIFIED" => {
            format!(
                "\\Cf\\file_set_last_modified({}, {})",
                get(args, 0),
                get(args, 1)
            )
        }
        "GETLOCALHOSTIP" => "\\Cf\\get_local_host_ip()".to_string(),
        "GETCONTEXTROOT" => "\\Cf\\get_context_root()".to_string(),
        "SERIALIZE" => format!("\\Cf\\cf_serialize({})", get(args, 0)),
        "DESERIALIZE" => format!("\\Cf\\cf_deserialize({})", get(args, 0)),
        "TOJSON" => format!("\\Cf\\to_json({})", get(args, 0)),
        "OBJECTSAVE" => format!("\\Cf\\object_save({}, {})", get(args, 0), get(args, 1)),
        "OBJECTLOAD" => format!("\\Cf\\object_load({})", get(args, 0)),
        "OBJECTEQUALS" => format!("\\Cf\\object_equals({}, {})", get(args, 0), get(args, 1)),
        "ENCRYPTBINARY" => format!("\\Cf\\encrypt_binary({})", args.join(", ")),
        "DECRYPTBINARY" => format!("\\Cf\\decrypt_binary({})", args.join(", ")),
        "ASTYPE" => format!("\\Cf\\as_type({}, {})", get(args, 0), get(args, 1)),
        "ISTIMESPAN" => format!("\\Cf\\is_timespan({})", get(args, 0)),
        "ISXMLROOT" => format!("\\Cf\\is_xml_root({})", get(args, 0)),
        "RETHROW" => {
            if args.is_empty() {
                "\\Cf\\rethrow()".to_string()
            } else {
                format!("\\Cf\\rethrow({})", get(args, 0))
            }
        }
        "SESSIONSTARTSESSION" => "\\Cf\\session_start_session()".to_string(),
        "GETPROFILESTRING" => format!(
            "\\Cf\\get_profile_string({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "SETPROFILESTRING" => format!(
            "\\Cf\\set_profile_string({}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            get(args, 3)
        ),
        "GETPROFILESECTIONS" => format!("\\Cf\\get_profile_sections({})", get(args, 0)),
        "GETVFSMETADATA" => {
            if args.is_empty() {
                "\\Cf\\get_vfs_metadata()".to_string()
            } else {
                format!("\\Cf\\get_vfs_metadata({})", get(args, 0))
            }
        }
        "GETBUILTINFUNCTION" => format!("\\Cf\\get_builtin_function({})", get(args, 0)),
        "GETFUNCTIONCALLEDBY" => "\\Cf\\get_function_called_by()".to_string(),
        "RANGRANGE" | "RANDRANGE" => {
            format!("\\Cf\\rand_range({}, {})", get(args, 0), get(args, 1))
        }
        "APPLICATIONSTART" => "\\Cf\\application_start()".to_string(),
        "APPLICATIONSTOP" => "\\Cf\\application_stop()".to_string(),
        "ARRAYNEWNEXT" => "\\Cf\\array_new_next()".to_string(),
        "STRUCTISCASESENSITIVE" => format!("\\Cf\\struct_is_case_sensitive({})", get(args, 0)),
        "CACHEGETMETADATA" => format!("\\Cf\\cache_get_metadata({})", get(args, 0)),
        "CACHEGETPROPERTIES" => {
            if args.is_empty() {
                "\\Cf\\cache_get_properties()".to_string()
            } else {
                format!("\\Cf\\cache_get_properties({})", get(args, 0))
            }
        }
        "CACHESETPROPERTIES" => {
            if args.len() > 1 {
                format!(
                    "\\Cf\\cache_set_properties({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\cache_set_properties({})", get(args, 0))
            }
        }
        "ENTITYNAMEARRAY" => "\\Cf\\entity_name_array()".to_string(),
        "ENTITYNAMEARRAYBYID" => "\\Cf\\entity_name_array_by_id()".to_string(),
        "CFTHREAD" => {
            // Function form rare — start named empty thread scope
            if args.is_empty() {
                "\\Cf\\Thread::run('cfthread', function(){})".to_string()
            } else {
                format!(
                    "\\Cf\\Thread::run({}, function(){{}})",
                    get(args, 0)
                )
            }
        }
        "DIRECTORYLIST" => {
            match args.len() {
                0 => "\\Cf\\directory_list('')".to_string(),
                1 => format!("\\Cf\\directory_list({})", get(args, 0)),
                2 => format!(
                    "\\Cf\\directory_list({}, {})",
                    get(args, 0),
                    get(args, 1)
                ),
                3 => format!(
                    "\\Cf\\directory_list({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                ),
                4 => format!(
                    "\\Cf\\directory_list({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                ),
                _ => format!(
                    "\\Cf\\directory_list({}, {}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3),
                    get(args, 4)
                ),
            }
        }
        "BINARYENCODE" => format!("\\Cf\\binary_encode({}, {})", get(args, 0), get(args, 1)),
        "BINARYDECODE" => format!("\\Cf\\binary_decode({}, {})", get(args, 0), get(args, 1)),
        // CF binary values are \Cf\Binary objects wrapping raw bytes.
        "ISBINARY" => format!("({} instanceof \\Cf\\Binary)", get(args, 0)),
        "CHARSETENCODE" => format!("\\Cf\\charset_encode({}, {})", get(args, 0), get(args, 1)),
        "CHARSETDECODE" => format!("\\Cf\\charset_decode({}, {})", get(args, 0), get(args, 1)),
        "DOLLARFORMAT" => format!("'$' . number_format({}, 2)", get(args, 0)),
        "FORMATBASEN" => format!("base_convert({}, 10, {})", get(args, 0), get(args, 1)),
        "INPUTBASEN" => format!("base_convert({}, {}, 10)", get(args, 0), get(args, 1)),
        "JSFORMAT" | "JSSTRINGFORMAT" => format!("\\Cf\\js_string_format({})", get(args, 0)),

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
        // CF Int() floors; Fix() truncates toward zero
        "INT" => format!("(int)floor({})", get(args, 0)),
        "FIX" => format!("(int)({})", get(args, 0)),
        "SQR" | "SQRT" => format!("sqrt({})", get(args, 0)),
        "LOG" => format!(
            "(function($x){{ $x=(float)$x; if ($x <= 0.0) throw new \\Cf\\ExpressionException('Logarithm domain error'); return log($x); }})({})",
            get(args, 0)
        ),
        "LOG10" => format!(
            "(function($x){{ $x=(float)$x; if ($x <= 0.0) throw new \\Cf\\ExpressionException('Logarithm domain error'); return log10($x); }})({})",
            get(args, 0)
        ),
        "EXP" => format!("exp({})", get(args, 0)),
        "SGN" | "SIGN" => format!("((($x={}) <=> 0))", get(args, 0)),
        "MAX" => format!("max({}, {})", get(args, 0), get(args, 1)),
        "MIN" => format!("min({}, {})", get(args, 0), get(args, 1)),
        "PI" => "M_PI".to_string(),
        "RAND" | "RND" => {
            // CF rand([algorithm]) → [0,1). Optional algorithm name is accepted.
            if args.is_empty() {
                "\\Cf\\cf_rand()".to_string()
            } else {
                format!("\\Cf\\cf_rand({})", get(args, 0))
            }
        }
        "RANDOMIZE" => {
            if args.len() > 1 {
                format!("\\Cf\\cf_randomize({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\cf_randomize({})", get(args, 0))
            }
        }
        "RANDRANGE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\cf_rand_range({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\cf_rand_range({}, {})", get(args, 0), get(args, 1))
            }
        }
        "VAL" => format!("floatval({})", get(args, 0)),
        "SIN" => format!("sin({})", get(args, 0)),
        "COS" => format!("cos({})", get(args, 0)),
        "TAN" => format!("tan({})", get(args, 0)),
        "ATAN" | "ATN" => format!("atan({})", get(args, 0)),
        "BITAND" => format!("\\Cf\\bit_and({}, {})", get(args, 0), get(args, 1)),
        "BITOR" => format!("\\Cf\\bit_or({}, {})", get(args, 0), get(args, 1)),
        "BITXOR" => format!("\\Cf\\bit_xor({}, {})", get(args, 0), get(args, 1)),
        "BITNOT" => format!("\\Cf\\bit_not({})", get(args, 0)),
        "BITSHIFTLEFT" | "BITSHLN" => {
            format!("\\Cf\\bit_shl({}, {})", get(args, 0), get(args, 1))
        }
        "BITSHIFTRIGHT" | "BITSHRN" => {
            format!("\\Cf\\bit_shr({}, {})", get(args, 0), get(args, 1))
        }

        // ─── Date Functions ───────────────────────────────────────────────────
        "NOW" => "new \\DateTime()".to_string(),
        "NOWUTC" => {
            "new \\DateTime('now', new \\DateTimeZone('UTC'))".to_string()
        }
        "DATE" => "date('Y-m-d')".to_string(),
        "TIME" => "date('H:i:s')".to_string(),
        "YEAR" => format!("(int)\\Cf\\dt({})->format('Y')", get(args, 0)),
        "MONTH" => format!("(int)\\Cf\\dt({})->format('n')", get(args, 0)),
        "DAY" => format!("(int)\\Cf\\dt({})->format('j')", get(args, 0)),
        "HOUR" => format!("(int)\\Cf\\dt({})->format('G')", get(args, 0)),
        "MINUTE" => format!("(int)\\Cf\\dt({})->format('i')", get(args, 0)),
        "SECOND" => format!("(int)\\Cf\\dt({})->format('s')", get(args, 0)),
        "DAYSINMONTH" => format!("(int)\\Cf\\dt({})->format('t')", get(args, 0)),
        "DAYOFYEAR" => format!("((int)\\Cf\\dt({})->format('z') + 1)", get(args, 0)),
        "DAYOFWEEK" => format!("(int)\\Cf\\dt({})->format('w') + 1", get(args, 0)),
        "WEEKOFYEAR" | "WEEK" => format!("(int)\\Cf\\dt({})->format('W')", get(args, 0)),
        "QUARTER" => format!("(int)ceil(((int)\\Cf\\dt({})->format('n')) / 3)", get(args, 0)),
        "DATEADD" => format!("\\Cf\\date_add({}, {}, {})", get(args, 0), get(args, 1), get(args, 2)),
        "DATEDIFF" => format!("\\Cf\\date_diff({}, {}, {})", get(args, 0), get(args, 1), get(args, 2)),
        "DATECOMPARE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\date_compare({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\date_compare({}, {})", get(args, 0), get(args, 1))
            }
        }
        "DATEPART" => format!("\\Cf\\date_part({}, {})", get(args, 0), get(args, 1)),
        "DATEFORMAT" => {
            if args.len() > 1 {
                format!("\\Cf\\date_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\date_format({})", get(args, 0))
            }
        }
        "TIMEFORMAT" => {
            if args.len() > 1 {
                format!("\\Cf\\time_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\time_format({})", get(args, 0))
            }
        }
        "DATETIMEFORMAT" => {
            if args.len() > 1 {
                format!("\\Cf\\date_time_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\date_time_format({})", get(args, 0))
            }
        }
        "ISDATE" => format!("\\Cf\\is_date({})", get(args, 0)),
        "PARSEDATETIME" => {
            if args.len() > 1 {
                format!("\\Cf\\parse_datetime({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\parse_datetime({})", get(args, 0))
            }
        }
        "CREATEDATETIME" => {
            if args.len() >= 7 {
                format!(
                    "\\Cf\\create_datetime({}, {}, {}, {}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3),
                    get(args, 4),
                    get(args, 5),
                    get(args, 6)
                )
            } else if args.len() >= 6 {
                format!(
                    "\\Cf\\create_datetime({}, {}, {}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3),
                    get(args, 4),
                    get(args, 5)
                )
            } else {
                format!("\\Cf\\dt({})", get(args, 0))
            }
        }
        "CREATEDATE" => format!(
            "\\Cf\\create_date({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "CREATETIME" => format!(
            "\\Cf\\create_time({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "CREATEODBCDATE" => format!("\\Cf\\create_odbc_date({})", get(args, 0)),
        "CREATEODBCTIME" => format!("\\Cf\\create_odbc_time({})", get(args, 0)),
        "CREATEODBCDATETIME" => format!("\\Cf\\create_odbc_datetime({})", get(args, 0)),
        "DATECONVERT" => format!("\\Cf\\date_convert({}, {})", get(args, 0), get(args, 1)),
        "SETTIMEZONE" => format!("\\Cf\\tz_set({})", get(args, 0)),
        "GETTIMEZONE" => "\\Cf\\tz_get()".to_string(),
        "GETTIMEZONEINFO" => {
            "([ 'utcTotalOffset' => (int)(new \\DateTime('now', new \\DateTimeZone(\\Cf\\tz_get())))->getOffset(), 'timezone' => \\Cf\\tz_get() ])".to_string()
        }
        "SETLOCALE" => format!("\\Cf\\locale_set({})", get(args, 0)),
        "GETLOCALE" => "\\Cf\\locale_get()".to_string(),
        "LSNUMBERFORMAT" => {
            if args.len() > 1 {
                format!("\\Cf\\ls_number_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\ls_number_format({})", get(args, 0))
            }
        }
        "LSCURRENCYFORMAT" => {
            if args.len() > 1 {
                format!("\\Cf\\ls_currency_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\ls_currency_format({})", get(args, 0))
            }
        }
        "LSEUROCURRENCYFORMAT" => {
            if args.len() > 1 {
                format!(
                    "\\Cf\\ls_euro_currency_format({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\ls_euro_currency_format({})", get(args, 0))
            }
        }
        "LSDATEFORMAT" => {
            if args.len() > 1 {
                format!("\\Cf\\ls_date_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\ls_date_format({})", get(args, 0))
            }
        }
        "LSTIMEFORMAT" => {
            if args.len() > 1 {
                format!("\\Cf\\ls_time_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\ls_time_format({})", get(args, 0))
            }
        }
        "LSDATETIMEFORMAT" => {
            if args.len() > 1 {
                format!("\\Cf\\ls_datetime_format({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\ls_datetime_format({})", get(args, 0))
            }
        }
        "LSPARSENUMBER" => format!("\\Cf\\ls_parse_number({})", get(args, 0)),
        "LSPARSECURRENCY" => format!("\\Cf\\ls_parse_currency({})", get(args, 0)),
        "LSPARSEDATETIME" => format!("\\Cf\\ls_parse_datetime({})", get(args, 0)),
        "LSISNUMERIC" => format!("\\Cf\\ls_is_numeric({})", get(args, 0)),
        "LSISCURRENCY" => format!("\\Cf\\ls_is_currency({})", get(args, 0)),
        "LSISDATE" => format!("\\Cf\\ls_is_date({})", get(args, 0)),
        "JAVACAST" => {
            // javacast("null", "") → null; other types fall through as value
            let ty = get(args, 0);
            if ty.contains("null") {
                "null".to_string()
            } else {
                get(args, 1)
            }
        }
        "CREATETIMESPAN" => {
            // CreateTimeSpan(days, hours, minutes, seconds) → seconds
            format!(
                "({} * 86400 + {} * 3600 + {} * 60 + {})",
                get(args, 0),
                get(args, 1),
                get(args, 2),
                get(args, 3)
            )
        }

        // ─── List Functions ───────────────────────────────────────────────────
        "LISTAPPEND" => format!(r"\Cf\list_append({})", args.join(", ")),
        "LISTLEN" | "LISTLENGTH" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("count(explode({}, {}))", delim, get(args, 0))
        }
        "LISTGETAT" => {
            let delim = if args.len() > 2 { get(args, 2) } else { "\",\"".to_string() };
            // CF is 1-based
            format!("explode({}, {})[{} - 1]", delim, get(args, 0), get(args, 1))
        }
        "LISTFIND" | "LISTFINDNOCASE" => {
            let mut params = vec![get(args, 0), get(args, 1)];
            if let Some(delim) = args.get(2).filter(|s| s.as_str() != "null") {
                params.push(delim.clone());
            }
            if upper == "LISTFINDNOCASE" {
                params.push("nocase: true".into());
            }
            if let Some(include_empty) = args.get(3) {
                params.push(format!("includeEmptyFields: {}", include_empty));
            }
            format!("\\Cf\\list_find({})", params.join(", "))
        }
        "LISTCONTAINS" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_contains({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_contains({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTCONTAINSNOCASE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_contains_nocase({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!(
                    "\\Cf\\list_contains_nocase({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "LISTVALUECOUNT" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_value_count({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_value_count({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTVALUECOUNTNOCASE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_value_count_nocase({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!(
                    "\\Cf\\list_value_count_nocase({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "LISTCOMPACT" => {
            if args.len() > 1 {
                format!("\\Cf\\list_compact({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\list_compact({})", get(args, 0))
            }
        }
        "LISTITEMTRIM" => {
            if args.len() > 1 {
                format!("\\Cf\\list_item_trim({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\list_item_trim({})", get(args, 0))
            }
        }
        "LISTINDEXEXISTS" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_index_exists({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!(
                    "\\Cf\\list_index_exists({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "LISTRESTAT" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_rest_at({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_rest_at({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTMAP" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_map({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_map({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTFILTER" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_filter({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_filter({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTREDUCE" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\list_reduce({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else if args.len() > 2 {
                format!(
                    "\\Cf\\list_reduce({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_reduce({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTEACH" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_each({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_each({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTEVERY" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_every({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_every({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTSOME" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_some({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_some({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTPREPEND" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_prepend({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_prepend({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTSETAT" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\list_set_at({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "\\Cf\\list_set_at({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "LISTQUALIFY" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\list_qualify({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\list_qualify({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LISTSORT" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\list_sort({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else if args.len() > 2 {
                format!(
                    "\\Cf\\list_sort({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() > 1 {
                format!("\\Cf\\list_sort({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\list_sort({})", get(args, 0))
            }
        }
        "LISTTOARRAY" => format!(r"\Cf\list_to_array({})", args.join(", ")),
        "LISTFIRST" => format!(r"\Cf\list_first({})", args.join(", ")),
        "LISTLAST" => format!(r"\Cf\list_last({})", args.join(", ")),
        "LISTREST" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("implode({1}, array_slice(explode({1}, {0}), 1))", get(args, 0), delim)
        }
        "LISTCHANGEDELIMS" => {
            // ListChangeDelims(list, newDelim [, oldDelim = ","])
            let old = if args.len() > 2 {
                get(args, 2)
            } else {
                "\",\"".to_string()
            };
            format!("str_replace({}, {}, {})", old, get(args, 1), get(args, 0))
        }
        "LISTDELETEAT" => {
            let delim = if args.len() > 2 { get(args, 2) } else { "\",\"".to_string() };
            format!(
                "(function($list, $pos, $delim) {{ $parts = explode($delim, $list); array_splice($parts, ((int)$pos) - 1, 1); return implode($delim, $parts); }})({}, {}, {})",
                get(args, 0),
                get(args, 1),
                delim
            )
        }
        "LISTREMOVEDUPLICATES" => {
            let delim = if args.len() > 1 { get(args, 1) } else { "\",\"".to_string() };
            format!("implode({1}, array_unique(explode({1}, {0})))", get(args, 0), delim)
        }

        // ─── Struct Functions ─────────────────────────────────────────────────
        "STRUCTNEW" => {
            if args.is_empty() {
                "\\Cf\\struct_new()".to_string()
            } else {
                format!("\\Cf\\struct_new({})", get(args, 0))
            }
        }
        // ─── Query Functions ──────────────────────────────────────────────────
        "QUERYEXECUTE" => {
            if args.len() >= 3 {
                format!(
                    "\\Cf\\query_execute({}, {}, {}, get_defined_vars())",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() == 2 {
                format!("\\Cf\\query_execute({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\query_execute({})", get(args, 0))
            }
        }
        "QUERYNEW" => {
            if args.len() >= 3 {
                format!(
                    "\\Cf\\query_new({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() == 2 {
                format!("\\Cf\\query_new({}, {})", get(args, 0), get(args, 1))
            } else if args.len() == 1 {
                format!("\\Cf\\query_new({})", get(args, 0))
            } else {
                "\\Cf\\query_new('')".to_string()
            }
        }
        "QUERYADDROW" => {
            if args.len() > 1 {
                format!("\\Cf\\query_add_row({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\query_add_row({})", get(args, 0))
            }
        }
        "QUERYSETCELL" => format!(
            "\\Cf\\query_set_cell({}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            if args.len() > 3 {
                get(args, 3)
            } else {
                "1".to_string()
            }
        ),
        "QUERYGETCELL" | "QUERYCELL" => format!(
            "\\Cf\\query_get_cell({}, {}, {})",
            get(args, 0),
            get(args, 1),
            if args.len() > 2 {
                get(args, 2)
            } else {
                "1".to_string()
            }
        ),
        "QUERYRECORDCOUNT" => format!("\\Cf\\query_record_count({})", get(args, 0)),
        "QUERYCOLUMNLIST" => format!("\\Cf\\query_column_list({})", get(args, 0)),
        "QUERYCOLUMNEXISTS" => {
            format!(
                "\\Cf\\query_column_exists({}, {})",
                get(args, 0),
                get(args, 1)
            )
        }
        "QUERYADDCOLUMN" => {
            if args.len() >= 4 {
                format!(
                    "\\Cf\\query_add_column({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else if args.len() == 3 {
                format!(
                    "\\Cf\\query_add_column({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!(
                    "\\Cf\\query_add_column({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "QUERYDELETEROW" => {
            format!(
                "\\Cf\\query_delete_row({}, {})",
                get(args, 0),
                get(args, 1)
            )
        }
        "QUERYDELETECOLUMN" => {
            format!(
                "\\Cf\\query_delete_column({}, {})",
                get(args, 0),
                get(args, 1)
            )
        }
        "QUERYCLEAR" => format!("\\Cf\\query_clear({})", get(args, 0)),
        "QUERYCOLUMNDATA" => {
            format!(
                "\\Cf\\query_column_data({}, {})",
                get(args, 0),
                get(args, 1)
            )
        }
        "QUERYROWDATA" => {
            format!(
                "\\Cf\\query_row_data({}, {})",
                get(args, 0),
                get(args, 1)
            )
        }
        "QUERYSORT" => {
            if args.len() >= 3 {
                format!(
                    "\\Cf\\query_sort({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\query_sort({}, {})", get(args, 0), get(args, 1))
            }
        }
        "QUERYEACH" => {
            format!("\\Cf\\query_each({}, {})", get(args, 0), get(args, 1))
        }
        "QUERYFILTER" => {
            format!("\\Cf\\query_filter({}, {})", get(args, 0), get(args, 1))
        }
        "QUERYMAP" => {
            format!("\\Cf\\query_map({}, {})", get(args, 0), get(args, 1))
        }
        "QUERYREDUCE" => {
            if args.len() >= 3 {
                format!(
                    "\\Cf\\query_reduce({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\query_reduce({}, {})", get(args, 0), get(args, 1))
            }
        }
        "VALUELIST" => {
            if args.len() >= 3 {
                format!(
                    "\\Cf\\value_list({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() == 2 {
                format!("\\Cf\\value_list({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\value_list({})", get(args, 0))
            }
        }
        "QUOTEDVALUELIST" => {
            if args.len() >= 3 {
                format!(
                    "\\Cf\\quoted_value_list({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() == 2 {
                format!(
                    "\\Cf\\quoted_value_list({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\quoted_value_list({})", get(args, 0))
            }
        }
        "STRUCTINSERT" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\struct_insert({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else {
                format!(
                    "\\Cf\\struct_insert({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "STRUCTDELETE" => format!("\\Cf\\struct_delete({0}, {1})", get(args, 0), get(args, 1)),
        "STRUCTFIND" => format!("\\Cf\\struct_find({0}, {1})", get(args, 0), get(args, 1)),
        "STRUCTGET" => format!("\\Cf\\struct_get({})", get(args, 0)),
        "STRUCTKEYEXISTS" | "STRUCTHASKEY" => {
            let st = get(args, 0);
            let key = get(args, 1);
            // `structKeyExists(arguments, "entry")` → `$entry !== null` (omit vs passed).
            if st == crate::codegen::emit_ctx::arguments_scope_php() {
                if let Some(name) = php_string_literal_contents(&key) {
                    let id = crate::codegen::emit_ctx::php_ident(name);
                    if crate::codegen::emit_ctx::is_formal(&id) {
                        let sp = crate::codegen::emit_ctx::formal_spelling(name)
                            .unwrap_or(id);
                        return Some(format!("(${} !== null)", sp));
                    }
                }
            }
            // Always runtime helper — CF also accepts components (method/property exists).
            // `isset($obj['x'])` fatals on non-ArrayAccess objects.
            format!("\\Cf\\struct_key_exists({}, {})", st, key)
        }
        "STRUCTKEYLIST" => {
            let delim = if args.len() > 1 {
                get(args, 1)
            } else {
                "\",\"".to_string()
            };
            format!(
                "implode({}, array_keys(\\Cf\\Value::toArray({})))",
                delim,
                get(args, 0)
            )
        }
        "STRUCTKEYARRAY" => format!(
            "new \\ArrayObject(array_keys(\\Cf\\Value::toArray({})))",
            get(args, 0)
        ),
        "STRUCTCOUNT" => format!("count({})", get(args, 0)),
        "STRUCTCOPY" => format!("\\Cf\\struct_copy({})", get(args, 0)),
        "STRUCTISEMPTY" => format!("(count({}) === 0)", get(args, 0)),
        "STRUCTUPDATE" => format!(
            "\\Cf\\struct_update({0}, {1}, {2})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "STRUCTAPPEND" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\struct_append({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\struct_append({}, {})", get(args, 0), get(args, 1))
            }
        }
        "STRUCTEACH" => format!("\\Cf\\struct_each({}, {})", get(args, 0), get(args, 1)),
        "STRUCTMAP" => format!("\\Cf\\struct_map({}, {})", get(args, 0), get(args, 1)),
        "STRUCTFILTER" => format!("\\Cf\\struct_filter({}, {})", get(args, 0), get(args, 1)),
        "STRUCTREDUCE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\struct_reduce({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\struct_reduce({}, {})", get(args, 0), get(args, 1))
            }
        }
        "STRUCTVALUEARRAY" => format!("array_values(\\Cf\\Value::toArray({}))", get(args, 0)),
        "STRUCTCLEAR" => format!("\\Cf\\struct_clear({})", get(args, 0)),
        "STRUCTFINDKEY" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\struct_find_key({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!(
                    "\\Cf\\struct_find_key({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "STRUCTFINDVALUE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\struct_find_value({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!(
                    "\\Cf\\struct_find_value({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "DUPLICATE" => format!("\\Cf\\duplicate({})", get(args, 0)),

        // ─── Type-Check Functions ─────────────────────────────────────────────
        "ISARRAY" if args.len() > 1 => {
            format!("\\Cf\\array_has_dimension({}, {})", get(args, 0), get(args, 1))
        }
        "ISARRAY" => format!("\\Cf\\is_list({})", get(args, 0)),
        "ISSTRUCT" => format!("\\Cf\\is_structish({})", get(args, 0)),
        "ISNUMERIC" => format!("is_numeric({})", get(args, 0)),
        // ISBOOLEAN mapped below via is_boolean_cf
        "ISSIMPLEVALUE" => format!("(!is_array({}) && !is_object({}))", get(args, 0), get(args, 0)),
        "ISDEFINED" => {
            // `isDefined("Arguments.foo")` with declared formal → `$foo !== null`.
            let first_arg = get(args, 0);
            let first_trim = first_arg.trim();
            if let Some(path) = first_trim
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| {
                    first_trim
                        .strip_prefix('\'')
                        .and_then(|s| s.strip_suffix('\''))
                })
            {
                if let Some(rest) = path
                    .strip_prefix("Arguments.")
                    .or_else(|| path.strip_prefix("arguments."))
                {
                    let ident = crate::codegen::emit_ctx::php_ident(rest);
                    if crate::codegen::emit_ctx::is_formal(&ident) {
                        return Some(format!("(${} !== null)", ident));
                    }
                }
            }
            // Pass caller locals so bare / dotted names like onApplicationStart and
            // sessionData.mura.showTrace resolve (CF isDefined looks in variables scope).
            let scope = crate::codegen::emit_ctx::arguments_scope_php();
            if scope == "$arguments" {
                format!("\\Cf\\is_defined({}, \\get_defined_vars())", get(args, 0))
            } else {
                format!("\\Cf\\is_defined({}, \\get_defined_vars(), {scope} ?? [])", get(args, 0))
            }
        }
        "ISNULL" => format!("is_null({})", get(args, 0)),
        "ISOBJECT" => format!("is_object({})", get(args, 0)),
        "ISQUERY" => format!("\\Cf\\is_query({})", get(args, 0)),
        "ISCUSTOMFUNCTION" => format!("is_callable({})", get(args, 0)),
        "ISCLOSURE" => format!("({} instanceof \\Closure)", get(args, 0)),
        "ARGUMENTCOUNT" => "\\func_num_args()".to_string(),
        "INVOKE" => {
            if args.len() >= 3 {
                format!("\\Cf\\invoke({}, {}, {})", get(args, 0), get(args, 1), get(args, 2))
            } else if args.len() >= 2 {
                format!("\\Cf\\invoke({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\invoke({})", get(args, 0))
            }
        }
        "TYPEOF" => format!("gettype({})", get(args, 0)),
        "ISINSTANCE" | "ISINSTANCEOF" => {
            format!("\\Cf\\is_instance_of({}, {})", get(args, 0), get(args, 1))
        }
        "GETMETADATA" | "GETCOMPONENTMETADATA" => format!("\\Cf\\get_metadata({})", get(args, 0)),
        "GETFUNCTIONLIST" => "\\Cf\\get_function_list()".to_string(),
        "ISUSERINROLE" => format!("\\Cf\\is_user_in_role({})", get(args, 0)),
        "GETAUTHUSER" => "\\Cf\\get_auth_user()".to_string(),
        "ISUSERLOGGEDIN" => "\\Cf\\is_user_logged_in()".to_string(),
        "GETUSERROLES" => "\\Cf\\get_user_roles()".to_string(),
        "GETAPPLICATIONSETTINGS" | "GETAPPLICATIONMETADATA" => {
            "\\Cf\\get_application_metadata()".to_string()
        }

        // ─── Encoding / security helpers ──────────────────────────────────────
        "ESAPIENCODE" => {
            format!("\\Cf\\esapi_encode({}, {})", get(args, 0), get(args, 1))
        },
        "ENCODEFORHTML" => format!("\\Cf\\encode_for_html({})", get(args, 0)),
        "ENCODEFORHTMLATTRIBUTE" => format!(
            "\\Cf\\encode_for_html_attribute({})",
            get(args, 0)
        ),
        "ENCODEFORJAVASCRIPT" | "ENCODEFORJS" => {
            format!("\\Cf\\encode_for_javascript({})", get(args, 0))
        },
        "ENCODEFORURL" => format!("rawurlencode((string)({}))", get(args, 0)),
        "ENCODEFORXML" | "ENCODEFORXMLATTRIBUTE" => {
            format!("\\Cf\\encode_for_xml({})", get(args, 0))
        },
        "ENCODEFORCSS" => format!("\\Cf\\encode_for_css({})", get(args, 0)),
        "ENCODEFORXPATH" => format!("\\Cf\\encode_for_xpath({})", get(args, 0)),
        "ENCODEFORLDAP" => format!("\\Cf\\encode_for_ldap({})", get(args, 0)),
        "ENCODEFORDN" => format!("\\Cf\\encode_for_dn({})", get(args, 0)),
        "REESCAPE" => format!("preg_quote((string)({}), '/')", get(args, 0)),
        "INSERT" => format!(
            "\\Cf\\str_insert({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "PARSENUMBER" => {
            if args.len() > 1 {
                format!("\\Cf\\parse_number({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\parse_number({})", get(args, 0))
            }
        }
        "CANONICALIZE" => {
            if args.len() > 1 {
                format!("\\Cf\\canonicalize({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\canonicalize({})", get(args, 0))
            }
        }
        "HMAC" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\Crypto::hmac({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\Crypto::hmac({}, {})", get(args, 0), get(args, 1))
            }
        }

        // ─── Dump / empty / tick / paths ───────────────────────────────────────
        "WRITEDUMP" => {
            if args.len() > 1 {
                format!("\\Cf\\write_dump({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\write_dump({})", get(args, 0))
            }
        }
        "ISJSON" => format!("\\Cf\\is_json({})", get(args, 0)),
        "ISEMPTY" => format!("\\Cf\\is_empty({})", get(args, 0)),
        "GETTICKCOUNT" => "\\Cf\\get_tick_count()".to_string(),
        "GETTEMPFILE" => {
            if args.len() > 1 {
                format!("\\Cf\\get_temp_file({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\get_temp_file({})", get(args, 0))
            }
        }
        "GETTEMPDIRECTORY" => "sys_get_temp_dir()".to_string(),
        "GETHTTPREQUESTDATA" => "\\Cf\\get_http_request_data()".to_string(),
        // Charset tagging is a no-op under PHP (mbstring / default_charset handle encoding).
        "SETENCODING" => "null".to_string(),
        "GETCURRENTTEMPLATEPATH" => "(__FILE__)".to_string(),
        // CF base template = the requested entry script, not the app root directory.
        "GETBASETEMPLATEPATH" => "(\\Cf\\get_base_template_path())".to_string(),
        "CREATEGUID" => "strtoupper(sprintf('%08X-%04X-%04X-%04X-%012X', random_int(0, 0xffffffff), random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0xffff), random_int(0, 0xffffffffffff)))".to_string(),

        // ─── Cache builtins ───────────────────────────────────────────────────
        "CACHEGET" => format!("\\Cf\\cache_get({})", get(args, 0)),
        "CACHEPUT" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\cache_put({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\cache_put({}, {})", get(args, 0), get(args, 1))
            }
        }
        "CACHEREMOVE" => format!("\\Cf\\cache_remove({})", get(args, 0)),
        "CACHECLEAR" => "\\Cf\\cache_clear()".to_string(),
        "CACHEGETALLIDS" => "\\Cf\\Cache::getAllIds()".to_string(),

        // ─── File streaming ───────────────────────────────────────────────────
        "FILEOPEN" => format!("\\Cf\\file_open({})", args.join(", ")),
        "FILEREADLINE" => format!("\\Cf\\file_read_line({})", get(args, 0)),
        "FILEWRITELINE" => format!("\\Cf\\file_write_line({}, {})", get(args, 0), get(args, 1)),
        "FILESEEK" => format!("\\Cf\\file_seek({}, {})", get(args, 0), get(args, 1)),
        "FILESKIPBYTES" => format!("\\Cf\\file_skip_bytes({}, {})", get(args, 0), get(args, 1)),
        "FILECLOSE" => format!("\\Cf\\file_close({})", get(args, 0)),
        "FILEISEOF" => format!("\\Cf\\file_is_eof({})", get(args, 0)),

        // ─── Thread builtins ──────────────────────────────────────────────────
        "THREADJOIN" => {
            if args.is_empty() {
                "\\Cf\\thread_join()".to_string()
            } else if args.len() > 1 {
                format!("\\Cf\\thread_join({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\thread_join({})", get(args, 0))
            }
        }
        "THREADTERMINATE" => format!("\\Cf\\thread_terminate({})", get(args, 0)),
        "ISTHREADALIVE" => format!("\\Cf\\is_thread_alive({})", get(args, 0)),
        "RUNASYNC" => {
            if args.len() > 1 {
                format!("\\Cf\\run_async({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\run_async({})", get(args, 0))
            }
        }
        "GETPAGECONTEXT" => "\\Cf\\get_page_context()".to_string(),
        "LOCATION" => {
            if args.is_empty() {
                "\\Cf\\location('')".to_string()
            } else {
                format!("\\Cf\\location({})", get(args, 0))
            }
        }
        "ECHO" => format!("echo \\Cf\\Value::string({})", get(args, 0)),
        "ABORT" => {
            if args.is_empty() {
                "\\Cf\\cf_abort()".to_string()
            } else {
                // optional showError message — echo then onAbort + exit
                format!(
                    "(echo \\Cf\\Value::string({}), \\Cf\\cf_abort(null, {}))",
                    get(args, 0),
                    get(args, 0)
                )
            }
        }
        "THROW" => {
            if args.is_empty() {
                "throw new \\Cf\\Exception('Application', '')".to_string()
            } else if args.len() == 1 {
                format!(
                    "throw new \\Cf\\Exception('Application', \\Cf\\Value::string({}))",
                    get(args, 0)
                )
            } else {
                format!(
                    "throw new \\Cf\\Exception(\\Cf\\Value::string({}), \\Cf\\Value::string({}))",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "TOSCRIPT" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\to_script({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() > 1 {
                format!("\\Cf\\to_script({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\to_script({})", get(args, 0))
            }
        }

        // ─── Object / Component ────────────────────────────────────────────────
        "CREATEOBJECT" => {
            // createObject("component", "pkg.Name") [, ctor args...]
            if args.is_empty() {
                "\\Cf\\create_object(null)".to_string()
            } else if args.len() == 1 {
                format!("\\Cf\\create_object({})", get(args, 0))
            } else {
                let rest: Vec<String> = args.iter().skip(2).cloned().collect();
                if rest.is_empty() {
                    format!(
                        "\\Cf\\create_object({}, {})",
                        get(args, 0),
                        get(args, 1)
                    )
                } else {
                    format!(
                        "\\Cf\\create_object({}, {}, {})",
                        get(args, 0),
                        get(args, 1),
                        rest.join(", ")
                    )
                }
            }
        }

        // ─── Utility Functions ────────────────────────────────────────────────
        "WRITELOG" => format!("error_log({})", get(args, 0)),
        "WRITEOUTPUT" => format!("echo \\Cf\\Value::string({})", get(args, 0)),
        "SERIALIZEJSON" => {
            if args.len() > 1 {
                format!(
                    "\\Cf\\serialize_json({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\serialize_json({})", get(args, 0))
            }
        }
        "DESERIALIZEJSON" => format!("\\Cf\\deserialize_json({})", get(args, 0)),
        // DOMDocument::loadXML is instance+bool; thin wrap returns the document.
        "XMLPARSE" => format!("\\Cf\\dom_load_xml({})", get(args, 0)),
        "XMLNEW" => {
            if args.is_empty() {
                "\\Cf\\xml_new()".to_string()
            } else {
                format!("\\Cf\\xml_new({})", get(args, 0))
            }
        }
        "XMLELEMNEW" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\xml_elem_new({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\xml_elem_new({}, {})", get(args, 0), get(args, 1))
            }
        }
        "XMLCHILDNEW" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\xml_child_new({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() > 1 {
                format!("\\Cf\\xml_child_new({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\xml_child_new({})", get(args, 0))
            }
        }
        "XMLVALIDATE" => {
            if args.len() > 1 {
                format!("\\Cf\\xml_validate({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\xml_validate({})", get(args, 0))
            }
        }
        "XMLGETNODETYPE" => format!("\\Cf\\xml_get_node_type({})", get(args, 0)),
        "XMLFORMAT" => format!("\\Cf\\xml_format({})", get(args, 0)),
        "XMLSEARCH" => format!(
            "\\Cf\\xml_search({}, {})",
            get(args, 0),
            get(args, 1)
        ),
        "ISXML" | "ISXMLDOC" | "ISXMLELEM" | "ISXMLNODE" => {
            format!("({} instanceof \\DOMNode)", get(args, 0))
        }
        "TOBASE64" => format!("base64_encode({})", get(args, 0)),
        "TOBINARY" => format!("new \\Cf\\Binary(base64_decode({}))", get(args, 0)),
        // CF: Hash(string [, algorithm [, encoding]]) — default MD5 / CFMX_COMPAT.
        // Emit \\Cf\\hash_cf so blank / CF algo names never hit PHP hash() ValueError.
        "HASH" => {
            if args.len() <= 1 {
                format!("\\Cf\\hash_cf({})", get(args, 0))
            } else if args.len() == 2 {
                format!("\\Cf\\hash_cf({}, {})", get(args, 0), get(args, 1))
            } else {
                format!(
                    "\\Cf\\hash_cf({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            }
        }
        "ENCRYPT" => format!("\\Cf\\encrypt({})", args.join(", ")),
        "DECRYPT" => format!("\\Cf\\decrypt({})", args.join(", ")),
        "GENERATESECRETKEY" => {
            if args.len() > 1 {
                format!(
                    "\\Cf\\generate_secret_key({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else if args.is_empty() {
                "\\Cf\\generate_secret_key()".to_string()
            } else {
                format!("\\Cf\\generate_secret_key({})", get(args, 0))
            }
        }
        "GENERATETOKEN" => "bin2hex(random_bytes(32))".to_string(),
        "SLEEP" => format!("usleep({} * 1000)", get(args, 0)),
        "GETMETRICDATA" => {
            format!("/* {} — no PHP equivalent */ []", upper)
        }

        // Dynamic / session / misc
        // Evaluate/DE: expr_gen folds string literals; these are dynamic fallbacks.
        "EVALUATE" => {
            if args.is_empty() {
                "\\Cf\\evaluate()".to_string()
            } else {
                format!("\\Cf\\evaluate({})", args.join(", "))
            }
        }
        "DE" => format!("\\Cf\\de({})", get(args, 0)),
        "IIF" => format!(
            "\\Cf\\iif({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "SETVARIABLE" => format!("\\Cf\\set_variable({}, {})", get(args, 0), get(args, 1)),
        "GETVARIABLE" => format!("\\Cf\\get_variable({})", get(args, 0)),
        "SESSIONINVALIDATE" => "\\Cf\\session_invalidate()".to_string(),
        "SESSIONROTATE" => "\\Cf\\session_rotate()".to_string(),
        "TONUMERIC" => format!("\\Cf\\to_numeric({})", get(args, 0)),
        "URLDECODE" => format!("rawurldecode((string)({}))", get(args, 0)),
        "ISBOOLEAN" => format!("\\Cf\\is_boolean_cf({})", get(args, 0)),

        // Collections
        "ARRAYFINDALL" => format!("\\Cf\\array_find_all({}, {})", get(args, 0), get(args, 1)),
        "ARRAYFINDALLNOCASE" => {
            format!("\\Cf\\array_find_all_nocase({}, {})", get(args, 0), get(args, 1))
        }
        "ARRAYMERGE" => format!("\\Cf\\array_merge_cf({}, {})", get(args, 0), get(args, 1)),
        "ARRAYMEDIAN" => format!("\\Cf\\array_median({})", get(args, 0)),
        "ARRAYINDEXEXISTS" => {
            format!("\\Cf\\array_index_exists({}, {})", get(args, 0), get(args, 1))
        }
        "ARRAYISDEFINED" => {
            format!("\\Cf\\array_is_defined({}, {})", get(args, 0), get(args, 1))
        }
        "ARRAYTOSTRUCT" => format!("\\Cf\\array_to_struct({})", get(args, 0)),
        "STRUCTSORT" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\struct_sort({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else if args.len() > 2 {
                format!(
                    "\\Cf\\struct_sort({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() > 1 {
                format!("\\Cf\\struct_sort({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\struct_sort({})", get(args, 0))
            }
        }
        "STRUCTTOSORTED" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\struct_to_sorted({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() > 1 {
                format!("\\Cf\\struct_to_sorted({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\struct_to_sorted({})", get(args, 0))
            }
        }
        "STRUCTEVERY" => format!("\\Cf\\struct_every({}, {})", get(args, 0), get(args, 1)),
        "STRUCTSOME" => format!("\\Cf\\struct_some({}, {})", get(args, 0), get(args, 1)),
        "STRUCTEQUALS" => format!("\\Cf\\struct_equals({}, {})", get(args, 0), get(args, 1)),
        "QUERYGETROW" => {
            if args.len() > 1 {
                format!("\\Cf\\query_get_row({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\query_get_row({})", get(args, 0))
            }
        }
        "QUERYEVERY" => format!("\\Cf\\query_every({}, {})", get(args, 0), get(args, 1)),
        "QUERYSOME" => format!("\\Cf\\query_some({}, {})", get(args, 0), get(args, 1)),
        "QUERYREVERSE" => format!("\\Cf\\query_reverse({})", get(args, 0)),
        "QUERYSLICE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\query_slice({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\query_slice({}, {})", get(args, 0), get(args, 1))
            }
        }
        "QUERYCOLUMNARRAY" => format!("\\Cf\\query_column_array({})", get(args, 0)),
        "QUERYCURRENTROW" => format!("\\Cf\\query_current_row({})", get(args, 0)),
        "LISTINSERTAT" => format!(
            "\\Cf\\list_insert_at({}, {}, {}{})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            if args.len() > 3 {
                format!(", {}", get(args, 3))
            } else {
                String::new()
            }
        ),
        "GETTOKEN" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\get_token({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\get_token({}, {})", get(args, 0), get(args, 1))
            }
        }
        "LJUSTIFY" => format!("\\Cf\\ljustify({}, {})", get(args, 0), get(args, 1)),
        "RJUSTIFY" => format!("\\Cf\\rjustify({}, {})", get(args, 0), get(args, 1)),
        "CJUSTIFY" => format!("\\Cf\\cjustify({}, {})", get(args, 0), get(args, 1)),
        "REMOVECHARS" => format!(
            "\\Cf\\remove_chars({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),

        // Dates
        "MONTHASSTRING" => format!("\\Cf\\month_as_string({})", get(args, 0)),
        "DAYOFWEEKASSTRING" => format!("\\Cf\\day_of_week_as_string({})", get(args, 0)),
        "ISLEAPYEAR" => format!("\\Cf\\is_leap_year({})", get(args, 0)),
        "FIRSTDAYOFMONTH" => format!("\\Cf\\first_day_of_month({})", get(args, 0)),
        "DAYSINYEAR" => format!("\\Cf\\days_in_year({})", get(args, 0)),
        "GETHTTPTIMESTRING" => {
            if args.is_empty() {
                "\\Cf\\get_http_time_string()".to_string()
            } else {
                format!("\\Cf\\get_http_time_string({})", get(args, 0))
            }
        },

        // XML / image
        "XMLTRANSFORM" => format!("\\Cf\\xml_transform({}, {})", get(args, 0), get(args, 1)),
        "IMAGEREAD" => format!("\\Cf\\image_read({})", get(args, 0)),
        "IMAGEWRITE" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\image_write({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\image_write({}, {})", get(args, 0), get(args, 1))
            }
        }
        "IMAGERESIZE" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\image_resize({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else if args.len() > 2 {
                format!(
                    "\\Cf\\image_resize({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\image_resize({}, {})", get(args, 0), get(args, 1))
            }
        }
        "IMAGEINFO" => format!("\\Cf\\image_info({})", get(args, 0)),
        "IMAGEGETWIDTH" => format!("\\Cf\\image_get_width({})", get(args, 0)),
        "IMAGEGETHEIGHT" => format!("\\Cf\\image_get_height({})", get(args, 0)),
        "IMAGEGRAYSCALE" => format!("\\Cf\\image_grayscale({})", get(args, 0)),
        "IMAGEBLUR" => {
            if args.len() > 1 {
                format!("\\Cf\\image_blur({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\image_blur({})", get(args, 0))
            }
        }
        "IMAGESHARPEN" => format!("\\Cf\\image_sharpen({})", get(args, 0)),
        "IMAGECROP" => format!(
            "\\Cf\\image_crop({}, {}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            get(args, 3),
            get(args, 4)
        ),
        "IMAGEROTATE" => {
            if args.len() > 1 {
                format!("\\Cf\\image_rotate({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\image_rotate({})", get(args, 0))
            }
        }
        "IMAGENEW" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\image_new({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\image_new({}, {})", get(args, 0), get(args, 1))
            }
        }

        // ORM (Doctrine façade)
        "ENTITYNEW" => {
            if args.len() > 1 {
                format!("\\Cf\\entityNew({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\entityNew({})", get(args, 0))
            }
        }
        "ENTITYLOAD" => {
            let n = args.len().min(3);
            if n == 0 {
                "\\Cf\\entityLoad('')".to_string()
            } else {
                let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
                format!("\\Cf\\entityLoad({})", parts.join(", "))
            }
        }
        "ENTITYLOADBYPK" => format!(
            "\\Cf\\entityLoadByPK({}, {})",
            get(args, 0),
            get(args, 1)
        ),
        "ENTITYLOADBYEXAMPLE" => {
            if args.len() > 1 {
                format!(
                    "\\Cf\\entityLoadByExample({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\entityLoadByExample({})", get(args, 0))
            }
        }
        "ENTITYLOADALL" => format!("\\Cf\\entityLoadAll({})", get(args, 0)),
        "ENTITYSAVE" => {
            let n = args.len().min(3);
            if n <= 1 {
                format!("\\Cf\\entitySave({})", get(args, 0))
            } else {
                let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
                format!("\\Cf\\entitySave({})", parts.join(", "))
            }
        }
        "ENTITYDELETE" => {
            if args.len() > 1 {
                format!("\\Cf\\entityDelete({}, {})", get(args, 0), get(args, 1))
            } else {
                format!("\\Cf\\entityDelete({})", get(args, 0))
            }
        }
        "ENTITYMERGE" => format!("\\Cf\\entityMerge({})", get(args, 0)),
        "ENTITYRELOAD" => format!("\\Cf\\entityReload({})", get(args, 0)),
        "ENTITYNAME" => format!("\\Cf\\entityName({})", get(args, 0)),
        "ENTITYTOQUERY" => format!("\\Cf\\entityToQuery({})", get(args, 0)),
        "ORMEXECUTEQUERY" => {
            let n = args.len().min(4);
            if n == 0 {
                "\\Cf\\ormExecuteQuery('')".to_string()
            } else {
                let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
                format!("\\Cf\\ormExecuteQuery({})", parts.join(", "))
            }
        }
        "ORMFLUSH" => {
            if args.is_empty() {
                "\\Cf\\ormFlush()".to_string()
            } else {
                format!("\\Cf\\ormFlush({})", get(args, 0))
            }
        }
        "ORMFLUSHALL" => "\\Cf\\ormFlushAll()".to_string(),
        "ORMCLEARSESSION" => {
            if args.is_empty() {
                "\\Cf\\ormClearSession()".to_string()
            } else {
                format!("\\Cf\\ormClearSession({})", get(args, 0))
            }
        }
        "ORMCLOSESESSION" => {
            if args.is_empty() {
                "\\Cf\\ormCloseSession()".to_string()
            } else {
                format!("\\Cf\\ormCloseSession({})", get(args, 0))
            }
        }
        "ORMCLOSEALLSESSIONS" => "\\Cf\\ormCloseAllSessions()".to_string(),
        "ORMRELOAD" => "\\Cf\\ormReload()".to_string(),
        "ORMGETSESSION" => {
            if args.is_empty() {
                "\\Cf\\ormGetSession()".to_string()
            } else {
                format!("\\Cf\\ormGetSession({})", get(args, 0))
            }
        }
        "ORMGETSESSIONFACTORY" => {
            if args.is_empty() {
                "\\Cf\\ormGetSessionFactory()".to_string()
            } else {
                format!("\\Cf\\ormGetSessionFactory({})", get(args, 0))
            }
        }
        "ORMEVICTENTITY" => {
            if args.len() > 1 {
                format!(
                    "\\Cf\\ormEvictEntity({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\ormEvictEntity({})", get(args, 0))
            }
        }
        "ORMEVICTCOLLECTION" => {
            let n = args.len().min(3);
            if n == 0 {
                "\\Cf\\ormEvictCollection('', '')".to_string()
            } else {
                let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
                format!("\\Cf\\ormEvictCollection({})", parts.join(", "))
            }
        }
        "ORMEVICTQUERIES" => {
            let n = args.len().min(2);
            if n == 0 {
                "\\Cf\\ormEvictQueries()".to_string()
            } else {
                let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
                format!("\\Cf\\ormEvictQueries({})", parts.join(", "))
            }
        }
        "ORMINDEX" => {
            if args.is_empty() {
                "\\Cf\\ormIndex()".to_string()
            } else {
                format!("\\Cf\\ormIndex({})", get(args, 0))
            }
        }
        "ORMINDEXPURGE" => {
            if args.is_empty() {
                "\\Cf\\ormIndexPurge()".to_string()
            } else {
                format!("\\Cf\\ormIndexPurge({})", get(args, 0))
            }
        }
        "ORMSEARCH" => {
            let n = args.len().min(4);
            if n == 0 {
                "\\Cf\\ormSearch('')".to_string()
            } else {
                let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
                format!("\\Cf\\ormSearch({})", parts.join(", "))
            }
        }
        "ORMSEARCHOFFLINE" => {
            let n = args.len().min(4);
            if n == 0 {
                "\\Cf\\ormSearchOffline('')".to_string()
            } else {
                let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
                format!("\\Cf\\ormSearchOffline({})", parts.join(", "))
            }
        }

        // Spreadsheet
        "SPREADSHEETNEW" => {
            if args.is_empty() {
                "\\Cf\\spreadsheet_new()".to_string()
            } else if args.len() == 1 {
                format!("\\Cf\\spreadsheet_new({})", get(args, 0))
            } else {
                format!(
                    "\\Cf\\spreadsheet_new({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "SPREADSHEETREAD" => {
            if args.len() > 1 {
                format!(
                    "\\Cf\\spreadsheet_read({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\spreadsheet_read({})", get(args, 0))
            }
        }
        "SPREADSHEETWRITE" => {
            if args.len() > 3 {
                format!(
                    "\\Cf\\spreadsheet_write({}, {}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2),
                    get(args, 3)
                )
            } else if args.len() > 2 {
                format!(
                    "\\Cf\\spreadsheet_write({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!(
                    "\\Cf\\spreadsheet_write({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "SPREADSHEETADDROWS" | "SPREADSHEETADDROW" => {
            let fn_name = if upper == "SPREADSHEETADDROWS" {
                "spreadsheet_add_rows"
            } else {
                "spreadsheet_add_row"
            };
            let n = args.len().min(7);
            if n <= 1 {
                format!("\\Cf\\{}({}, null)", fn_name, get(args, 0))
            } else {
                let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
                format!("\\Cf\\{}({})", fn_name, parts.join(", "))
            }
        }
        "SPREADSHEETADDCOLUMN" => {
            let n = args.len().min(5);
            if n <= 1 {
                format!("\\Cf\\spreadsheet_add_column({}, null)", get(args, 0))
            } else {
                let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
                format!("\\Cf\\spreadsheet_add_column({})", parts.join(", "))
            }
        }
        "SPREADSHEETFORMATROW" => format!(
            "\\Cf\\spreadsheet_format_row({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "SPREADSHEETFORMATROWS" => format!(
            "\\Cf\\spreadsheet_format_rows({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "SPREADSHEETFORMATCOLUMN" => format!(
            "\\Cf\\spreadsheet_format_column({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "SPREADSHEETFORMATCOLUMNS" => format!(
            "\\Cf\\spreadsheet_format_columns({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "SPREADSHEETFORMATCELL" => format!(
            "\\Cf\\spreadsheet_format_cell({}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            get(args, 3)
        ),
        "SPREADSHEETFORMATCELLRANGE" => format!(
            "\\Cf\\spreadsheet_format_cell_range({}, {}, {}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            get(args, 3),
            get(args, 4),
            get(args, 5)
        ),
        "SPREADSHEETSETCELLVALUE" => format!(
            "\\Cf\\spreadsheet_set_cell({}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            get(args, 3)
        ),
        "SPREADSHEETGETCELLVALUE" => format!(
            "\\Cf\\spreadsheet_get_cell({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "SPREADSHEETSETCELLFORMULA" => format!(
            "\\Cf\\spreadsheet_set_cell_formula({}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            get(args, 3)
        ),
        "SPREADSHEETGETCELLFORMULA" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\spreadsheet_get_cell_formula({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else if args.len() == 1 {
                format!("\\Cf\\spreadsheet_get_cell_formula({})", get(args, 0))
            } else {
                format!(
                    "\\Cf\\spreadsheet_get_cell_formula({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "SPREADSHEETMERGECELLS" => format!(
            "\\Cf\\spreadsheet_merge_cells({}, {}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            get(args, 3),
            get(args, 4)
        ),
        "SPREADSHEETDELETEROW" => format!(
            "\\Cf\\spreadsheet_delete_row({}, {})",
            get(args, 0),
            get(args, 1)
        ),
        "SPREADSHEETDELETEROWS" => format!(
            "\\Cf\\spreadsheet_delete_rows({}, {})",
            get(args, 0),
            get(args, 1)
        ),
        "SPREADSHEETDELETECOLUMN" => format!(
            "\\Cf\\spreadsheet_delete_column({}, {})",
            get(args, 0),
            get(args, 1)
        ),
        "SPREADSHEETDELETECOLUMNS" => format!(
            "\\Cf\\spreadsheet_delete_columns({}, {})",
            get(args, 0),
            get(args, 1)
        ),
        "SPREADSHEETCREATESHEET" => {
            if args.len() > 1 {
                format!(
                    "\\Cf\\spreadsheet_create_sheet({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\spreadsheet_create_sheet({})", get(args, 0))
            }
        }
        "SPREADSHEETREMOVESHEET" => {
            if args.len() > 1 {
                format!(
                    "\\Cf\\spreadsheet_remove_sheet({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            } else {
                format!("\\Cf\\spreadsheet_remove_sheet({})", get(args, 0))
            }
        }
        "SPREADSHEETSETACTIVESHEET" => format!(
            "\\Cf\\spreadsheet_set_active_sheet({}, {})",
            get(args, 0),
            get(args, 1)
        ),
        "SPREADSHEETSETACTIVESHEETNUMBER" => format!(
            "\\Cf\\spreadsheet_set_active_sheet_number({}, {})",
            get(args, 0),
            get(args, 1)
        ),
        "SPREADSHEETSETCOLUMNWIDTH" => format!(
            "\\Cf\\spreadsheet_set_column_width({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "SPREADSHEETSETROWHEIGHT" => format!(
            "\\Cf\\spreadsheet_set_row_height({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "SPREADSHEETGETCOLUMNCOUNT" => {
            format!("\\Cf\\spreadsheet_get_column_count({})", get(args, 0))
        }
        "SPREADSHEETSHIFTROWS" => {
            let n = args.len().min(4);
            let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
            format!("\\Cf\\spreadsheet_shift_rows({})", parts.join(", "))
        }
        "SPREADSHEETSHIFTCOLUMNS" => {
            let n = args.len().min(4);
            let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
            format!("\\Cf\\spreadsheet_shift_columns({})", parts.join(", "))
        }
        "SPREADSHEETREADBINARY" => {
            format!("\\Cf\\spreadsheet_read_binary({})", get(args, 0))
        }
        "SPREADSHEETADDFREEZEPANE" | "SPREADSHEETADDFREEZEPANES" => format!(
            "\\Cf\\spreadsheet_add_freeze_pane({}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2)
        ),
        "SPREADSHEETADDAUTOFILTER" | "SPREADSHEETADDAUTOFILTERS" => format!(
            "\\Cf\\spreadsheet_add_autofilter({}, {})",
            get(args, 0),
            get(args, 1)
        ),
        "SPREADSHEETADDIMAGE" => {
            let n = args.len().min(5);
            let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
            format!("\\Cf\\spreadsheet_add_image({})", parts.join(", "))
        }
        "SPREADSHEETSETCELLCOMMENT" => format!(
            "\\Cf\\spreadsheet_set_cell_comment({}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            get(args, 3)
        ),
        "SPREADSHEETGETCELLCOMMENT" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\spreadsheet_get_cell_comment({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!("\\Cf\\spreadsheet_get_cell_comment({})", get(args, 0))
            }
        }
        "SPREADSHEETADDPAGEBREAKS" => {
            if args.len() > 2 {
                format!(
                    "\\Cf\\spreadsheet_add_pagebreaks({}, {}, {})",
                    get(args, 0),
                    get(args, 1),
                    get(args, 2)
                )
            } else {
                format!(
                    "\\Cf\\spreadsheet_add_pagebreaks({}, {})",
                    get(args, 0),
                    get(args, 1)
                )
            }
        }
        "SPREADSHEETADDSPLITPANE" => {
            let n = args.len().min(4);
            let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
            format!("\\Cf\\spreadsheet_add_split_pane({})", parts.join(", "))
        }
        "SPREADSHEETADDCHART" => {
            let n = args.len().min(5);
            let parts: Vec<_> = (0..n).map(|i| get(args, i)).collect();
            format!("\\Cf\\spreadsheet_add_chart({})", parts.join(", "))
        }
        "SPREADSHEETADDINFO" => format!(
            "\\Cf\\spreadsheet_add_info({}, {})",
            get(args, 0),
            get(args, 1)
        ),
        "SPREADSHEETSETHEADER" => format!(
            "\\Cf\\spreadsheet_set_header({}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            get(args, 3)
        ),
        "SPREADSHEETSETFOOTER" => format!(
            "\\Cf\\spreadsheet_set_footer({}, {}, {}, {})",
            get(args, 0),
            get(args, 1),
            get(args, 2),
            get(args, 3)
        ),
        "SPREADSHEETINFO" => format!("\\Cf\\spreadsheet_info({})", get(args, 0)),

        // Not found
        _ => return None,
    };

    Some(result)
}

/// CF named-parameter order for builtins (lowercase names).
fn builtin_param_names(name: &str) -> Option<&'static [&'static str]> {
    Some(match name.to_uppercase().as_str() {
        "ARRAYNEW" => &["dimension"],
        "FILEOPEN" => &["file", "mode", "charset", "seekable"],
        "FILEREAD" => &["file", "charset"],
        "FILEWRITE" => &["file", "data", "charset"],
        "FILEREADLINE" | "FILECLOSE" | "FILEISEOF" => &["file"],
        "FILEWRITELINE" => &["file", "text"],
        "FILESEEK" => &["file", "pos"],
        "FILESKIPBYTES" => &["file", "len"],
        "FILEUPLOAD" => &["destination", "filefield", "accept", "nameconflict", "strict", "allowedextensions"],
        "FILEUPLOADALL" => &["destination", "accept", "nameconflict", "strict"],
        "ENCRYPT" | "DECRYPT" => &["string", "key", "algorithm", "encoding", "ivorsalt", "iterations"],
        "ENCRYPTBINARY" | "DECRYPTBINARY" => &["bytes", "key", "algorithm", "ivorsalt", "iterations"],
        "ARRAYAPPEND" => &["array", "value", "merge"],
        "ARRAYPREPEND" => &["array", "value"],
        "ARRAYLEN" | "ARRAYLENGTH" => &["array"],
        "ARRAYFIND" | "ARRAYFINDNOCASE" => &["array", "value"],
        "ARRAYDELETE" | "ARRAYDELETENOCASE" => &["array", "value"],
        "ARRAYDELETEAT" | "ARRAYINSERTAT" => &["array", "position", "value"],
        "ARRAYSLICE" => &["array", "offset", "length"],
        "ARRAYSET" => &["array", "start", "end", "value"],
        "ARRAYSWAP" => &["array", "position1", "position2"],
        "STRUCTKEYEXISTS" => &["struct", "key"],
        "STRUCTFIND" | "STRUCTDELETE" => &["struct", "key"],
        "STRUCTINSERT" => &["struct", "key", "value", "allowoverwrite"],
        "DATEADD" => &["datepart", "number", "date"],
        "DATEDIFF" => &["datepart", "date1", "date2"],
        "DATECOMPARE" => &["date1", "date2", "datepart"],
        "DATEPART" => &["datepart", "date"],
        "DATEFORMAT" | "TIMEFORMAT" | "DATETIMEFORMAT" => &["date", "mask"],
        "DATECONVERT" => &["conversiontype", "date"],
        "CREATEDATE" => &["year", "month", "day"],
        "CREATETIME" => &["hour", "minute", "second"],
        "CREATEDATETIME" => &["year", "month", "day", "hour", "minute", "second"],
        "SETTIMEZONE" | "GETTIMEZONE" => &["timezone"],
        "SETLOCALE" => &["locale"],
        "LSDATEFORMAT" | "LSTIMEFORMAT" | "LSDATETIMEFORMAT" => &["date", "mask"],
        "LSNUMBERFORMAT" | "LSCURRENCYFORMAT" | "LSEUROCURRENCYFORMAT" => &["number", "type"],
        "LISTFIRST" | "LISTLAST" | "LISTLEN" => &["list", "delimiters"],
        "LISTAPPEND" => &["list", "value", "delimiter", "includeemptyfields"],
        "LISTTOARRAY" => &["list", "delimiter", "includeemptyfields", "multicharacterdelimiter"],
        "LISTFIND" | "LISTFINDNOCASE" => &["list", "value", "delimiters", "includeemptyfields"],
        "LISTGETAT" | "LISTSETAT" => &["list", "position", "value", "delimiters"],
        "MID" => &["string", "start", "count"],
        "LEFT" | "RIGHT" => &["string", "count"],
        "REPLACE" | "REPLACENOCASE" => &["string", "substring1", "substring2", "scope"],
        "REFIND" | "REFINDNOCASE" => &["reg_expression", "string", "start", "returnsubexpressions"],
        "REREPLACE" | "REREPLACENOCASE" => &["string", "reg_expression", "substring", "scope"],
        "UCASE" | "LCASE" | "TRIM" | "REVERSE" => &["string"],
        "LEN" | "LENGTH" => &["value"],
        "SERIALIZEJSON" => &["data", "queryformat"],
        "VAL" | "ASC" | "CHR" | "SGN" | "SIGN" | "ABS" | "SQR" | "SQRT" | "LOG" | "LOG10"
        | "EXP" | "INT" | "FIX" | "SIN" | "COS" | "TAN" => &["number"],
        "MAX" | "MIN" => &["number1", "number2"],
        "NUMBERFORMAT" => &["number", "mask"],
        "YESNOFORMAT" | "TRUEFALSEFORMAT" | "DECIMALFORMAT" => &["value"],
        "ISDEFINED" => &["variable"],
        "ISARRAY" => &["value", "dimension"],
        "ISSTRUCT" | "ISQUERY" | "ISBOOLEAN" | "ISNUMERIC" | "ISDATE" | "ISBINARY"
        | "ISNULL" | "ISOBJECT" | "ISCUSTOMFUNCTION" | "ISCLOSURE" => &["value"],
        "TOBINARY" | "TOBASE64" => &["data"],
        "INVOKE" => &["name", "arguments"],
        "QUERYADDROW" => &["query", "number"],
        "QUERYNEW" => &["columnlist", "columntypelist", "data"],
        "QUERYSETCELL" => &["query", "column", "value", "row"],
        "QUERYGETCELL" | "QUERYCELL" => &["query", "column", "row"],
        "QUERYDELETECOLUMN" => &["query", "column"],
        "QUERYSORT" => &["query", "column", "direction"],
        "QUERYEACH" | "QUERYFILTER" | "QUERYMAP" => &["query", "callback"],
        "QUERYREDUCE" => &["query", "callback", "initialvalue"],
        "VALUELIST" | "QUOTEDVALUELIST" => &["column", "delimiter"],
        _ => return None,
    })
}

/// Turn CF named args into positional PHP arg strings for `map_function`.
pub fn resolve_named_args(name: &str, named: &[(String, String)]) -> Option<Vec<String>> {
    let params = builtin_param_names(name)?;
    let mut out: Vec<Option<String>> = params.iter().map(|_| None).collect();
    for (k, v) in named {
        let key = k.to_lowercase();
        if let Some(i) = params.iter().position(|p| *p == key) {
            out[i] = Some(v.clone());
        } else {
            // Aliases
            let alias = match (name.to_uppercase().as_str(), key.as_str()) {
                ("ARRAYNEW", "dimensions") => Some(0),
                ("ISARRAY", "object") => Some(0),
                ("ISARRAY", "number") => Some(1),
                ("LEN" | "LENGTH", "string" | "object") => Some(0),
                ("SERIALIZEJSON", "var") => Some(0),
                ("SERIALIZEJSON", "serializequerybycolumns") => Some(1),
                ("LISTFIND" | "LISTFINDNOCASE", "delimiter") => Some(2),
                ("LISTTOARRAY", "delimiters") => Some(1),
                ("LISTAPPEND", "delimiters") => Some(2),
                ("FILEOPEN" | "FILEREAD" | "FILEWRITE", "filepath") => Some(0),
                ("FILEREAD" | "FILEWRITE" | "FILEREADLINE" | "FILEWRITELINE" | "FILECLOSE"
                    | "FILEISEOF" | "FILESEEK" | "FILESKIPBYTES", "fileobj" | "fileobject") => Some(0),
                ("FILEREAD", "buffersize") => Some(1),
                ("FILEWRITELINE", "data") => Some(1),
                ("ENCRYPT" | "DECRYPT", "iv_salt" | "ivsalt") => Some(4),
                ("ENCRYPTBINARY" | "DECRYPTBINARY", "iv_salt" | "ivsalt") => Some(3),
                ("DECRYPT", "encryptedstring" | "encrypted_string") => Some(0),
                ("ENCRYPTBINARY" | "DECRYPTBINARY", "binary") => Some(0),
                ("ARRAYAPPEND", "element") => Some(1usize),
                ("DATEADD", "datepart") => Some(0),
                ("STRUCTKEYEXISTS", "key") => Some(1),
                _ => None,
            };
            if let Some(i) = alias {
                if i < out.len() {
                    out[i] = Some(v.clone());
                }
            }
        }
    }
    // Trim trailing Nones but keep holes as null for earlier slots.
    while out.last().map(|x| x.is_none()).unwrap_or(false) {
        out.pop();
    }
    Some(
        out.into_iter()
            .map(|x| x.unwrap_or_else(|| "null".to_string()))
            .collect(),
    )
}

/// Returns true when `name` is a known CF built-in that has no PHP mapping yet.
/// Used so transpile emits E003 instead of a bare PHP call that fails at runtime.
pub fn is_known_unmapped_builtin(name: &str) -> bool {
    let upper = name.to_uppercase();
    if map_function(&upper, &[]).is_some() {
        return false;
    }
    is_known_cf_builtin(&upper)
}

/// Catalogue of CF / Lucee built-in function names (mapped + still missing).
/// Unmapped names in this set surface as E003; unknown names still fall through
/// so user UDFs keep working.
pub fn is_known_cf_builtin(name: &str) -> bool {
    matches!(
        name.to_uppercase().as_str(),
        // ── security / encoding ──
        "ENCODEFORHTML" | "ENCODEFORHTMLATTRIBUTE" | "ENCODEFORJAVASCRIPT"
            | "ENCODEFORURL" | "ENCODEFORXML" | "ENCODEFORXPATH" | "ENCODEFORCSS"
            | "ENCODEFORLDAP" | "ENCODEFORDN" | "CANONICALIZE" | "HMAC"
            | "GENERATESECRETKEY" | "ENCRYPT" | "DECRYPT" | "ENCRYPTBINARY"
            | "DECRYPTBINARY" | "HASH" | "GETAUTHUSER" | "ISUSERINROLE"
            | "ISUSERLOGGEDIN" | "GETUSERROLES"
        // ── dynamic evaluation ──
        | "EVALUATE" | "DE" | "IIF" | "SETVARIABLE" | "GETVARIABLE"
            | "PRECISIONEVALUATE"
        // ── dump / output / flow ──
        | "WRITEDUMP" | "WRITEOUTPUT" | "ECHO" | "ABORT" | "LOCATION"
            | "THROW" | "RETHROW"
        // ── JSON / serialize ──
        | "ISJSON" | "SERIALIZEJSON" | "DESERIALIZEJSON" | "SERIALIZE"
            | "DESERIALIZE" | "TOSCRIPT"
        // ── empty / type / meta ──
        | "ISEMPTY" | "ISNULL" | "ISARRAY" | "ISSTRUCT" | "ISQUERY"
            | "ISDATE" | "ISBINARY" | "ISBOOLEAN" | "ISNUMERIC" | "ISSIMPLEVALUE"
            | "ISOBJECT" | "ISCUSTOMFUNCTION" | "ISCLOSURE" | "ISDEFINED"
            | "ISVALID" | "ISXML" | "ISXMLDOC" | "ISXMLELEM" | "ISXMLNODE"
            | "ISXMLROOT" | "ISTIMESPAN" | "ISLEAPYEAR" | "ISINSTANCEOF"
            | "GETMETADATA" | "GETCOMPONENTMETADATA" | "GETFUNCTIONCALLEDBY"
            | "GETFUNCTIONLIST" | "GETAPPLICATIONMETADATA" | "GETPAGECONTEXT"
            | "DUPLICATE" | "ASTYPE"
        // ── path / request / env ──
        | "GETTEMPFILE" | "GETTEMPDIRECTORY" | "GETCURRENTTEMPLATEPATH"
            | "GETBASETEMPLATEPATH" | "GETCONTEXTROOT" | "GETDIRECTORYFROMPATH"
            | "GETFILEFROMPATH" | "EXPANDPATH" | "GETHTTPREQUESTDATA"
            | "GETHTTPTIMESTRING" | "GETTICKCOUNT" | "CREATEGUID" | "CREATEUUID"
            | "GETLOCALHOSTIP" | "GETVFSMETADATA" | "GETPROFILESTRING"
            | "SETPROFILESTRING" | "GETPROFILESECTIONS" | "GETBUILTINFUNCTION"
        // ── file streaming / upload ──
        | "FILEOPEN" | "FILEREAD" | "FILEREADLINE" | "FILEWRITE" | "FILEAPPEND"
            | "FILEWRITELINE" | "FILESEEK" | "FILESKIPBYTES"
            | "FILECLOSE" | "FILEISEOF" | "FILEEXISTS" | "FILECOPY" | "FILEMOVE"
            | "FILEDELETE" | "FILEUPLOAD" | "FILEUPLOADALL" | "FILEINFO"
            | "FILESETACCESSMODE" | "FILESETATTRIBUTE" | "FILESETLASTMODIFIED"
            | "GETFILEINFO" | "DIRECTORYEXISTS" | "DIRECTORYLIST" | "DIRECTORYCREATE"
            | "DIRECTORYDELETE" | "DIRECTORYCOPY" | "DIRECTORYRENAME"
        // ── cache / session / async ──
        | "CACHEGET" | "CACHEPUT" | "CACHEREMOVE" | "CACHECLEAR" | "CACHEGETALLIDS"
            | "CACHEGETMETADATA" | "CACHEGETPROPERTIES" | "CACHESETPROPERTIES"
            | "SESSIONINVALIDATE" | "SESSIONROTATE" | "SESSIONSTARTSESSION"
            | "RUNASYNC" | "THREADJOIN" | "THREADTERMINATE" | "ISTHREADALIVE"
            | "CFTHREAD"
        // ── string / list extras ──
        | "GETTOKEN" | "LISTVALUECOUNT" | "LISTVALUECOUNTNOCASE" | "LISTINSERTAT"
            | "LISTRESTAT" | "LISTCONTAINS" | "LISTCONTAINSNOCASE" | "LISTCOMPACT"
            | "LISTEVERY" | "LISTFILTER" | "LISTMAP" | "LISTREDUCE" | "LISTSOME"
            | "LISTEACH" | "LISTINDEXEXISTS" | "LISTITEMTRIM" | "LISTREMOVEDUPLICATES"
            | "LJUSTIFY" | "RJUSTIFY" | "CJUSTIFY" | "REMOVECHARS" | "INSERT"
            | "WRAP" | "SPANEXCLUDING" | "SPANINCLUDING" | "REESCAPE" | "REFIND"
            | "REFINDNOCASE" | "REMATCH" | "REMATCHNOCASE" | "REREPLACE"
            | "REREPLACENOCASE" | "UCASE" | "LCASE" | "TRIM" | "LTRIM" | "RTRIM"
            | "LEN" | "LENGTH" | "LEFT" | "RIGHT" | "MID" | "REVERSE" | "FIND"
            | "FINDNOCASE" | "FINDONEOF" | "REPLACE" | "REPLACENOCASE" | "REPLACELIST"
            | "COMPARE" | "COMPARENOCASE" | "ASC" | "CHR" | "VAL" | "HTMLCODEFORMAT"
            | "HTMLEDITFORMAT" | "JSSTRINGFORMAT" | "URLENCODEDFORMAT" | "URLDECODE"
            | "YESNOFORMAT" | "TRUEFALSEFORMAT" | "PARSENUMBER"
            | "TOSTRING" | "TOBINARY" | "TOBASE64" | "TONUMERIC" | "TOJSON"
        // ── list core ──
        | "LISTAPPEND" | "LISTPREPEND" | "LISTFIND" | "LISTFINDNOCASE" | "LISTFIRST"
            | "LISTLAST" | "LISTLEN" | "LISTLENGTH" | "LISTGETAT" | "LISTSETAT"
            | "LISTDELETEAT" | "LISTCHANGEDELIMS" | "LISTQUALIFY" | "LISTSORT"
            | "LISTTOARRAY" | "ARRAYTOLIST"
        // ── array ──
        | "ARRAYFINDALL" | "ARRAYFINDALLNOCASE" | "ARRAYMERGE" | "ARRAYMEDIAN"
            | "ARRAYINDEXEXISTS" | "ARRAYISDEFINED" | "ARRAYNEWNEXT"
            | "ARRAYNEW" | "ARRAYAPPEND" | "ARRAYPREPEND" | "ARRAYLEN" | "ARRAYLENGTH"
            | "ARRAYISEMPTY" | "ARRAYDELETE" | "ARRAYDELETEAT" | "ARRAYDELETENOCASE"
            | "ARRAYFIND" | "ARRAYFINDNOCASE" | "ARRAYCONTAINS" | "ARRAYCONTAINSNOCASE"
            | "ARRAYINSERTAT" | "ARRAYSET" | "ARRAYRESIZE" | "ARRAYSWAP" | "ARRAYSORT"
            | "ARRAYSLICE" | "ARRAYREVERSE" | "ARRAYSUM" | "ARRAYAVG" | "ARRAYMIN"
            | "ARRAYMAX" | "ARRAYEACH" | "ARRAYMAP" | "ARRAYFILTER" | "ARRAYREDUCE"
            | "ARRAYEVERY" | "ARRAYSOME" | "ARRAYCLEAR" | "ARRAYTOSTRUCT"
        // ── struct ──
        | "STRUCTSORT" | "STRUCTTOSORTED" | "STRUCTEQUALS" | "STRUCTISCASESENSITIVE"
            | "STRUCTNEW" | "STRUCTAPPEND" | "STRUCTCLEAR" | "STRUCTCOPY" | "STRUCTCOUNT"
            | "STRUCTDELETE" | "STRUCTFIND" | "STRUCTFINDKEY" | "STRUCTFINDVALUE"
            | "STRUCTINSERT" | "STRUCTISEMPTY" | "STRUCTKEYARRAY" | "STRUCTKEYEXISTS"
            | "STRUCTKEYLIST" | "STRUCTUPDATE" | "STRUCTEACH" | "STRUCTMAP"
            | "STRUCTFILTER" | "STRUCTREDUCE" | "STRUCTEVERY" | "STRUCTSOME"
            | "STRUCTGET" | "STRUCTHASKEY"
        // ── query ──
        | "QUERYGETROW" | "QUERYEVERY" | "QUERYSOME" | "QUERYCOLUMNARRAY"
            | "QUERYNEW" | "QUERYADDROW" | "QUERYSETCELL" | "QUERYADDCOLUMN"
            | "QUERYCOLUMNEXISTS" | "QUERYCOLUMNDATA" | "QUERYDELETECOLUMN"
            | "QUERYDELETEROW" | "QUERYEXECUTE" | "QUERYFILTER" | "QUERYMAP"
            | "QUERYREDUCE" | "QUERYREVERSE" | "QUERYROWDATA" | "QUERYSLICE"
            | "QUERYSORT" | "QUERYEACH" | "QUERYCURRENTROW" | "QUERYRECORDCOUNT"
            | "VALUELIST" | "QUOTEDVALUELIST"
        // ── date ──
        | "MONTHASSTRING" | "DAYOFWEEKASSTRING" | "FIRSTDAYOFMONTH" | "DAYSINYEAR"
            | "DAYSINMONTH" | "NOW" | "NOWUTC" | "CREATEDATE" | "CREATEDATETIME"
            | "CREATETIME" | "CREATETIMESPAN" | "CREATEODBCDATE" | "CREATEODBCTIME"
            | "CREATEODBCDATETIME" | "DATEADD" | "DATEDIFF" | "DATECOMPARE" | "DATEPART"
            | "DATEFORMAT" | "TIMEFORMAT" | "DATETIMEFORMAT" | "DATECONVERT"
            | "PARSEDATETIME" | "LSPARSEDATETIME" | "YEAR" | "MONTH"
            | "DAY" | "DAYOFWEEK" | "DAYOFYEAR" | "HOUR" | "MINUTE" | "SECOND"
            | "WEEK" | "QUARTER" | "GETTIMEZONEINFO" | "SETTIMEZONE" | "LSDATEFORMAT"
            | "LSTIMEFORMAT" | "LSDATETIMEFORMAT" | "LSISDATE" | "LSISCURRENCY"
            | "LSISNUMERIC" | "LSNUMBERFORMAT" | "LSCURRENCYFORMAT"
            | "LSEUROCURRENCYFORMAT"
        // ── math ──
        | "ABS" | "SGN" | "SQR" | "LOG" | "LOG10" | "EXP" | "FIX" | "INT" | "ROUND"
            | "CEILING" | "FLOOR" | "MIN" | "MAX" | "PI" | "RAND" | "RANDOMIZE"
            | "RANGRANGE" | "ATN" | "COS" | "SIN" | "TAN" | "INPUTBASEN" | "FORMATBASEN"
            | "NUMBERFORMAT" | "DECIMALFORMAT" | "DOLLARFORMAT"
        // ── xml ──
        | "XMLTRANSFORM" | "XMLNEW" | "XMLCHILDNEW" | "XMLPARSE" | "XMLSEARCH"
            | "XMLVALIDATE" | "XMLGETNODETYPE" | "XMLELEMNEW" | "XMLFORMAT"
        // ── ORM / image / spreadsheet / misc ──
        | "ORMEXECUTEQUERY" | "ORMGETSESSION" | "ORMCLEARSESSION" | "ORMFLUSH"
            | "ORMRELOAD" | "ENTITYLOAD" | "ENTITYLOADBYPK" | "ENTITYLOADBYEXAMPLE"
            | "ENTITYNEW" | "ENTITYSAVE" | "ENTITYDELETE" | "ENTITYTOQUERY"
            | "ENTITYNAMEARRAY" | "ENTITYNAMEARRAYBYID"
            | "IMAGENEW" | "IMAGEREAD" | "IMAGEWRITE" | "IMAGEGETWIDTH"
            | "IMAGEGETHEIGHT" | "IMAGERESIZE" | "IMAGECROP" | "IMAGEROTATE"
            | "IMAGEGRAYSCALE" | "IMAGEBLUR" | "IMAGESHARPEN" | "IMAGEINFO"
            | "SPREADSHEETNEW" | "SPREADSHEETREAD" | "SPREADSHEETWRITE" | "SPREADSHEETREADBINARY"
            | "SPREADSHEETADDROW" | "SPREADSHEETADDROWS" | "SPREADSHEETADDCOLUMN"
            | "SPREADSHEETFORMATROW" | "SPREADSHEETFORMATROWS"
            | "SPREADSHEETFORMATCOLUMN" | "SPREADSHEETFORMATCOLUMNS"
            | "SPREADSHEETFORMATCELL" | "SPREADSHEETFORMATCELLRANGE"
            | "SPREADSHEETSETCELLVALUE" | "SPREADSHEETGETCELLVALUE"
            | "SPREADSHEETSETCELLFORMULA" | "SPREADSHEETGETCELLFORMULA"
            | "SPREADSHEETMERGECELLS"
            | "SPREADSHEETDELETEROW" | "SPREADSHEETDELETEROWS"
            | "SPREADSHEETDELETECOLUMN" | "SPREADSHEETDELETECOLUMNS"
            | "SPREADSHEETCREATESHEET" | "SPREADSHEETREMOVESHEET"
            | "SPREADSHEETSETACTIVESHEET" | "SPREADSHEETSETACTIVESHEETNUMBER"
            | "SPREADSHEETSETCOLUMNWIDTH" | "SPREADSHEETSETROWHEIGHT"
            | "SPREADSHEETGETCOLUMNCOUNT" | "SPREADSHEETSHIFTROWS" | "SPREADSHEETSHIFTCOLUMNS"
            | "SPREADSHEETADDFREEZEPANE" | "SPREADSHEETADDFREEZEPANES" | "SPREADSHEETADDINFO"
            | "SPREADSHEETADDAUTOFILTER" | "SPREADSHEETADDAUTOFILTERS" | "SPREADSHEETADDIMAGE"
            | "SPREADSHEETSETCELLCOMMENT" | "SPREADSHEETGETCELLCOMMENT"
            | "SPREADSHEETADDPAGEBREAKS" | "SPREADSHEETADDSPLITPANE"
            | "SPREADSHEETADDCHART"
            | "SPREADSHEETSETHEADER" | "SPREADSHEETSETFOOTER" | "SPREADSHEETINFO"
            | "OBJECTLOAD" | "OBJECTSAVE" | "OBJECTEQUALS" | "CREATEOBJECT"
            | "INVOKE" | "APPLICATIONSTOP" | "APPLICATIONSTART"
    )
}

/// Get the nth argument string, returning `"null"` if out of bounds.
fn get(args: &[String], i: usize) -> String {
    args.get(i).cloned().unwrap_or_else(|| "null".to_string())
}

/// Contents of a PHP `"…"` / `'…'` literal, if `php` is exactly one (raw slice, escapes intact).
fn php_string_literal_contents(php: &str) -> Option<&str> {
    let t = php.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[t.len() - 1] == b'"') || (b[0] == b'\'' && b[t.len() - 1] == b'\'') {
            return Some(&t[1..t.len() - 1]);
        }
    }
    None
}

/// Decoded CF string from a PHP `"…"` / `'…'` emit (undoes `\$`, `\"`, `\\`, …).
fn php_string_literal_value(php: &str) -> Option<String> {
    let t = php.trim();
    if t.len() < 2 {
        return None;
    }
    let bytes = t.as_bytes();
    let (quote, raw) = if bytes[0] == b'"' && bytes[t.len() - 1] == b'"' {
        ('"', &t[1..t.len() - 1])
    } else if bytes[0] == b'\'' && bytes[t.len() - 1] == b'\'' {
        ('\'', &t[1..t.len() - 1])
    } else {
        return None;
    };
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('$') if quote == '"' => out.push('$'),
                Some('"') if quote == '"' => out.push('"'),
                Some('\'') if quote == '\'' => out.push('\''),
                Some('\\') => out.push('\\'),
                Some('n') if quote == '"' => out.push('\n'),
                Some('t') if quote == '"' => out.push('\t'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// Root of an `isDefined("root…")` path → PHP bag / variable expression.
fn isdefined_root_php(root_cf: &str) -> String {
    match root_cf.to_lowercase().as_str() {
        "url" => "$_GET".to_string(),
        "form" => "$_POST".to_string(),
        "cookie" => "$_COOKIE".to_string(),
        "session" => "$_SESSION".to_string(),
        "application" => "$application".to_string(),
        "request" => "$request".to_string(),
        "cgi" | "server" => "$_SERVER".to_string(),
        "arguments" => crate::codegen::emit_ctx::arguments_scope_php(),
        "local" => "$local".to_string(),
        "attributes" => "$attributes".to_string(),
        "variables" => "$variables".to_string(),
        "this" => "$this".to_string(),
        _ => format!("${}", crate::codegen::emit_ctx::php_ident(root_cf)),
    }
}

/// CF 1-based list/array position → PHP 0-based for helpers that take offsets.
/// Literal `1` folds to `0`; dynamics become `((expr) - 1)`.
fn php_zero_based_list_offset(cf_pos_php: &str) -> String {
    let t = cf_pos_php.trim();
    if let Ok(n) = t.parse::<i64>() {
        if n >= 1 {
            return (n - 1).to_string();
        }
    }
    format!("(({}) - 1)", t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn array_append() {
        let r = map_function("ArrayAppend", &["$arr".to_string(), "$val".to_string()]);
        assert_eq!(r, Some("\\Cf\\array_append($arr, $val)".to_string()));
    }

    #[test]
    fn list_last_slash_uses_basename() {
        let r = map_function("ListLast", &["$path".to_string(), "\"/\"".to_string()]);
        assert_eq!(
            r,
            Some("basename(rtrim(str_replace('\\\\', '/', (string)($path)), '/'))".to_string())
        );
        assert!(
            !r.as_ref().unwrap().contains("end(explode"),
            "end(explode(...)) is invalid PHP (by-ref)"
        );
        assert!(
            !r.as_ref().unwrap().contains("\\Cf\\list_last"),
            "should not emit Cf\\list_last helper"
        );
    }

    #[test]
    fn list_last_dot_uses_pathinfo() {
        let r = map_function("ListLast", &["$path".to_string(), "\".\"".to_string()]);
        assert_eq!(
            r,
            Some("pathinfo($path, PATHINFO_EXTENSION)".to_string())
        );
    }

    #[test]
    fn list_first_skips_empty_segments() {
        let r = map_function("ListFirst", &["$list".to_string(), "\",\"".to_string()]);
        let s = r.expect("ListFirst maps");
        assert!(s.contains("array_filter"));
        assert!(s.contains("explode"));
        assert!(!s.contains("\\Cf\\list_first"));
    }

    #[test]
    fn array_delete_at_folds_cf_one_to_php_zero() {
        let r = map_function("ArrayDeleteAt", &["$arr".to_string(), "1".to_string()]);
        assert_eq!(r, Some("\\Cf\\array_delete_at($arr, 0)".to_string()));
    }

    #[test]
    fn array_insert_at_folds_cf_one_to_php_zero() {
        let r = map_function(
            "ArrayInsertAt",
            &["$arr".to_string(), "1".to_string(), "\"x\"".to_string()],
        );
        assert_eq!(
            r,
            Some("\\Cf\\array_insert_at($arr, 0, \"x\")".to_string())
        );
    }

    #[test]
    fn array_slice_folds_cf_offset_one() {
        let r = map_function(
            "ArraySlice",
            &["$arr".to_string(), "1".to_string(), "2".to_string()],
        );
        assert_eq!(r, Some("\\Cf\\array_slice($arr, 0, 2)".to_string()));
    }

    #[test]
    fn array_set_folds_inclusive_cf_range() {
        let r = map_function(
            "ArraySet",
            &[
                "$arr".to_string(),
                "1".to_string(),
                "3".to_string(),
                "0".to_string(),
            ],
        );
        assert_eq!(r, Some("\\Cf\\array_set($arr, 0, 2, 0)".to_string()));
    }

    #[test]
    fn array_swap_folds_cf_positions() {
        let r = map_function(
            "ArraySwap",
            &["$arr".to_string(), "1".to_string(), "2".to_string()],
        );
        assert_eq!(r, Some("\\Cf\\array_swap($arr, 0, 1)".to_string()));
    }

    #[test]
    fn array_delete_at_dynamic_emits_minus_one() {
        let r = map_function("ArrayDeleteAt", &["$arr".to_string(), "$i".to_string()]);
        assert_eq!(
            r,
            Some("\\Cf\\array_delete_at($arr, (($i) - 1))".to_string())
        );
    }

    #[test]
    fn array_len() {
        let r = map_function("ArrayLen", &["$arr".to_string()]);
        assert!(
            r.as_ref().is_some_and(|s| s.contains("array_len") || s.contains("count(")),
            "ArrayLen should map, got {r:?}"
        );
    }

    #[test]
    fn ucase() {
        let r = map_function("UCase", &["$s".to_string()]);
        assert_eq!(
            r,
            Some("strtoupper((string)($s))".to_string())
        );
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
    fn known_unmapped_builtins_detect_high_traffic_names() {
        assert!(!is_known_unmapped_builtin("encodeForHTML")); // mapped
        assert!(!is_known_unmapped_builtin("evaluate")); // Wave 1
        assert!(!is_known_unmapped_builtin("de"));
        assert!(!is_known_unmapped_builtin("listMap"));
        assert!(!is_known_unmapped_builtin("queryReverse"));
        assert!(!is_known_unmapped_builtin("writeDump"));
        assert!(!is_known_unmapped_builtin("isJSON"));
        assert!(!is_known_unmapped_builtin("getToken")); // mapped
        assert!(!is_known_unmapped_builtin("arrayLen"));
        assert!(!is_known_unmapped_builtin("writeOutput"));
        assert!(!is_known_unmapped_builtin("myCustomHelper"));
        assert!(!is_known_unmapped_builtin("runAsync"));
        assert!(!is_known_unmapped_builtin("getPageContext"));
        assert!(!is_known_unmapped_builtin("xmlNew"));
        assert!(!is_known_unmapped_builtin("imageBlur"));
        assert!(!is_known_unmapped_builtin("encryptBinary"));
        assert!(!is_known_unmapped_builtin("directoryCopy"));
        assert!(!is_known_unmapped_builtin("serialize"));
        // unknown UDF name is not a "known unmapped" CF builtin
        assert!(!is_known_unmapped_builtin("definitelyNotACfBuiltin_xyz"));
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
