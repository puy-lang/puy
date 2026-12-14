type
  TStringBuilder = class
  private
    // The content is FBuffer[1..FLength]. The FKept code units after it are what the capacity
    // keeps past the end (after a shrink, a clear, a removal); the positions after those, up to
    // the capacity, hold #0 and are not stored. With nothing kept, appending is
    // `FBuffer := FBuffer + ...`, which the VM does in place with room to spare.
    FBuffer: string;
    FLength: Integer;
    FCapacity: Integer;
    FKept: Integer;
    function GetCapacity: Integer;
    procedure SetCapacity(Value: Integer);
    procedure SetLengthValue(Value: Integer);
    function GetChar(Index: Integer): Char;
    procedure SetChar(Index: Integer; Value: Char);
    procedure CheckCharIndex(Index: Integer);
    function CapacityFor(Required: Int64): Integer;
    procedure SetText(Value: string);
    function Content: string;
  public
    constructor Create; overload;
    constructor Create(Capacity: Integer); overload;
    constructor Create(const Value: string); overload;
    function Append(const Value: string): TStringBuilder; overload;
    function Append(Value: Char): TStringBuilder; overload;
    function Append(Value: Integer): TStringBuilder; overload;
    function Append(Value: Int64): TStringBuilder; overload;
    function Append(Value: Double): TStringBuilder; overload;
    function Append(Value: Boolean): TStringBuilder; overload;
    function AppendLine: TStringBuilder; overload;
    function AppendLine(const Value: string): TStringBuilder; overload;
    function AppendFormat(const Fmt: string; const Args: array of const): TStringBuilder;
    function Insert(Index: Integer; const Value: string): TStringBuilder;
    function Remove(StartIndex, RemoveLength: Integer): TStringBuilder;
    function Replace(const OldValue, NewValue: string): TStringBuilder;
    function Clear: TStringBuilder;
    function ToString: string; override;
    property Length: Integer read FLength write SetLengthValue;
    property Capacity: Integer read GetCapacity write SetCapacity;
    property Chars[Index: Integer]: Char read GetChar write SetChar; default;
  end;
