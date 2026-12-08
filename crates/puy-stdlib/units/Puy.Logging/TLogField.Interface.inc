// ===== TLogLevel, TLogField (docs/spec/stdlib/Puy.Logging/README.md 2, 3) =====

type
  // The levels of a record, lowest first.
  TLogLevel = (llTrace, llDebug, llInfo, llWarn, llError);

  // A field of a record: a key and a typed value. A group (LogGroup) holds its fields as a
  // TArray<TLogField> in Value.
  TLogField = record
  public
    Key: string;
    Value: TValue;
    function IsGroup: Boolean;
  end;

// A field made from a key and a value (an element of the fields of a call).
function LogField(const Key: string; const Value: TValue): TLogField;
// A group of fields under a key: an object in JSON, key.inner=... in text.
function LogGroup(const Key: string; const Fields: array of const): TLogField;
