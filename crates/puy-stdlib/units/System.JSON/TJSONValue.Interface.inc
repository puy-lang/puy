type
  TJSONValue = class abstract(TRefObject)
  protected
    function GetText: string; virtual;
  private
    function GetNull: Boolean;
    function ConvertTo(const Target: PTypeInfo): TValue;
  public
    class function Parse(const S: string): TJSONValue; overload; static;
    class function Parse(const S: string; const Options: TJSONParseOptions): TJSONValue; overload;
        static;
    class function Parse(const Data: TBytes): TJSONValue; overload; static;
    class function Parse(const Data: TBytes; const Options: TJSONParseOptions): TJSONValue;
        overload; static;
    class function Parse(const Stream: TStream): TJSONValue; overload; static;
    class function Parse(const Stream: TStream; const Options: TJSONParseOptions): TJSONValue;
        overload; static;
    function ToJSON: string;
    function ToString: string; override;
    function Format(Indentation: Integer = 4): string;
    procedure WriteTo(const Writer: TJsonTextWriter);
    function Clone: TJSONValue;
    function FindValue(const Path: string): TJSONValue;
    function GetValue<T>(const Path: string = ''): T; overload;
    function TryGetValue<T>(out Value: T): Boolean; overload;
    function TryGetValue<T>(const Path: string; out Value: T): Boolean; overload;
    function AsType<T>: T;
    property Value: string read GetText;
    property Null: Boolean read GetNull;
  end;
