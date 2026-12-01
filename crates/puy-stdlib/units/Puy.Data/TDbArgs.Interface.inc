type
  // Arguments given by name (docs/spec/stdlib/Puy.Data/README.md 3.2):
  // TDbArgs.Create.Add('name', 'Alice').Add('age', 30). A name is given to the driver as
  // written, and the driver matches it with the placeholders.
  TDbArgs = class(TRefObject)
  private
    FNames: TArray<string>;
    FValues: TArray<TDbValue>;
    FCount: Integer;
    function GetName(Index: Integer): string;
    function GetValue(Index: Integer): TDbValue;
  public
    function Add(const Name: string; const Value: TValue): TDbArgs; overload;
    function Add(const Name: string; const Value: TDbValue): TDbArgs; overload;
    property Count: Integer read FCount;
    property Names[Index: Integer]: string read GetName;
    property Values[Index: Integer]: TDbValue read GetValue;
  end;
