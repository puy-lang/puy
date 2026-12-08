type
  TJSONPair = class(TRefObject)
  private
    // The text of the key; its TJSONString is made when JsonString is first read for a pair
    // made by a parser
    FName: string;
    FJsonString: TJSONString;
    FJsonValue: TJSONValue;
    procedure Init(const Str: TJSONString; const Value: TJSONValue);
    function GetJsonString: TJSONString;
    // A pair of a parsed key and value (not nil)
    constructor CreateParsed(const Name: string; const Value: TJSONValue);
  public
    constructor Create(const Str: string; const Value: TJSONValue); overload;
    constructor Create(const Str: TJSONString; const Value: TJSONValue); overload;
    property JsonString: TJSONString read GetJsonString;
    property JsonValue: TJSONValue read FJsonValue;
  end;
