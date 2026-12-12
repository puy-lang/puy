type
  TJSONObject = class(TJSONValue)
  public
    type
      TEnumerator = record
      private
        FObject: TJSONObject;
        FIndex: Integer;
        function GetCurrent: TJSONPair;
      public
        function MoveNext: Boolean;
        property Current: TJSONPair read GetCurrent;
      end;
  private
    // The pairs are FPairs[0..FCount - 1] (a dynamic array, not a TList: releasing a tree then
    // costs no notification per pair)
    FPairs: TArray<TJSONPair>;
    FCount: Integer;
    FIndex: TDictionary<string, Integer>;
    FIndexValid: Boolean;
    function IndexOf(const Name: string): Integer;
    function GetCount: Integer;
    function GetPair(Index: Integer): TJSONPair;
    procedure Append(const Pair: TJSONPair);
    // Appends a pair whose key the object does not have (read by a parser that refused
    // duplicates), and builds the index of the keys once all are appended
    procedure AddParsed(const Name: string; const Value: TJSONValue);
    procedure IndexParsed;
  public
    constructor Create; overload;
    constructor Create(const Pair: TJSONPair); overload;
    destructor Destroy; override;
    class function ParseJSONValue(
      const Data: string;
      UseBool: Boolean = False;
      RaiseExc: Boolean = False
    ): TJSONValue; overload; static;
    class function ParseJSONValue(
      const Data: TBytes;
      Offset: Integer = 0;
      UseBool: Boolean = False;
      RaiseExc: Boolean = False
    ): TJSONValue; overload; static;
    function AddPair(const Pair: TJSONPair): TJSONObject; overload;
    function AddPair(const Str: string; const Val: TJSONValue): TJSONObject; overload;
    function AddPair(const Str: TJSONString; const Val: TJSONValue): TJSONObject; overload;
    function AddPair(const Str: string; const Val: string): TJSONObject; overload;
    function AddPair(const Str: string; Val: Int64): TJSONObject; overload;
    function AddPair(const Str: string; Val: Double): TJSONObject; overload;
    function AddPair(const Str: string; Val: Boolean): TJSONObject; overload;
    function RemovePair(const PairName: string): TJSONPair;
    function Get(const Name: string): TJSONPair; overload;
    function Get(Index: Integer): TJSONPair; overload;
    function GetValue(const Name: string): TJSONValue; overload;
    function GetEnumerator: TEnumerator;
    property Count: Integer read GetCount;
    property Pairs[Index: Integer]: TJSONPair read GetPair;
  end;
