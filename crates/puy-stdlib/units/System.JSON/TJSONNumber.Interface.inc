type
  TJSONNumber = class(TJSONValue)
  private
    FText: string;
    constructor CreateToken(const Text: string);
    procedure RequireInteger;
    function ReadInt64(const TargetName: string; MinValue, MaxValue: Int64): Int64;
    function ReadDouble(const TargetName: string): Double;
    function GetAsInt: Integer;
    function GetAsInt64: Int64;
    function GetAsUInt64: UInt64;
    function GetAsDouble: Double;
    function GetAsCurrency: Currency;
    function GetIsInteger: Boolean;
  protected
    function GetText: string; override;
  public
    constructor Create(Value: Integer); overload;
    constructor Create(Value: Int64); overload;
    constructor Create(Value: UInt64); overload;
    constructor Create(Value: Double); overload;
    constructor Create(Value: Currency); overload;
    constructor Create(const Text: string); overload;
    property AsInt: Integer read GetAsInt;
    property AsInt64: Int64 read GetAsInt64;
    property AsUInt64: UInt64 read GetAsUInt64;
    property AsDouble: Double read GetAsDouble;
    property AsCurrency: Currency read GetAsCurrency;
    property IsInteger: Boolean read GetIsInteger;
  end;
