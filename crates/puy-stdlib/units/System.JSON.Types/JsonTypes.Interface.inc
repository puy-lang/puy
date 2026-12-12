type
  TJSONDuplicateKeys = (dkError, dkLastWins);

  TJSONParseOptions = record
    DuplicateKeys: TJSONDuplicateKeys;
    StrictUnicode: Boolean;
    MaxDepth: Integer;
    MaxBytes: Int64;
    class function Default: TJSONParseOptions; static;
  end;

  EJSONException = class(Exception);

  EJSONParseException = class(EJSONException)
  private
    FLine: Integer;
    FColumn: Integer;
    FOffset: Int64;
    FPath: string;
  strict protected
    class procedure RaiseAt(
      const Reason, Path: string;
      Line, Column: Integer;
      Offset: Int64
    ); static;
  public
    property Line: Integer read FLine;
    property Column: Integer read FColumn;
    property Offset: Int64 read FOffset;
    property Path: string read FPath;
  end;
