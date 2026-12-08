type
  // The kinds of value a database stores (the storage classes of SQLite; a driver of another
  // database maps its types onto them).
  TDbValueKind = (dvNull, dvInteger, dvFloat, dvText, dvBlob);

  // A value given to or read from a database (docs/spec/stdlib/Puy.Data/README.md 3). The
  // As* functions read it as a Pascal type by the rules of 3.3, and raise EDbError for a kind
  // the type does not accept.
  TDbValue = record
  private
    FKind: TDbValueKind;
    FInteger: Int64;
    FFloat: Double;
    FText: string;
    FBlob: TBytes;
  public
    class function Null: TDbValue; static;
    class function FromInt64(V: Int64): TDbValue; static;
    class function FromDouble(V: Double): TDbValue; static;
    class function FromText(const V: string): TDbValue; static;
    class function FromBlob(const V: TBytes): TDbValue; static;
    class function FromBoolean(V: Boolean): TDbValue; static;
    class function FromCurrency(V: Currency): TDbValue; static;
    class function FromDateTime(V: TDateTime): TDbValue; static;
    class function FromInstant(const V: TInstant): TDbValue; static;
    // The text of TSerialRules.GuidToString (lowercase, without braces).
    class function FromGUID(const V: TGUID): TDbValue; static;
    // An element of an `array of const` or a value of TDbArgs (3.2).
    class function FromValue(const V: TValue): TDbValue; static;

    function IsNull: Boolean;
    function AsInt64: Int64;
    function AsDouble: Double;
    function AsString: string;
    function AsBytes: TBytes;
    function AsBoolean: Boolean;
    function AsCurrency: Currency;
    function AsDateTime: TDateTime;
    function AsInstant: TInstant;
    function AsGUID: TGUID;
    // NULL, the number, the text in quotes, or the bytes as x'0a1b'.
    function ToString: string;

    property Kind: TDbValueKind read FKind;
  end;
