// puy-test: test-ext, memory-limit=2000000
program ExtLogNoMemory;

// Without the memory to give the records of an extension to the handler, they are written without
// it, and the result of the function is not lost (docs/spec/extensions.md 5.10).
uses
  System.SysUtils, Puy.Logging, TestExt;

type
  THandler = class(TInterfacedObject, ILogHandler)
  public
    function Enabled(Level: TLogLevel; const Logger: string): Boolean;
    procedure Handle(const Rec: TLogRecord);
  end;

function THandler.Enabled(Level: TLogLevel; const Logger: string): Boolean;
begin
  Result := True;
end;

procedure THandler.Handle(const Rec: TLogRecord);
begin
  WriteLn(Rec.Message, ' ', Rec.Fields[0].Value.ToString);
end;

begin
  TLog.SetHandler(THandler.Create);
  // The registers of the handler are there from here on
  LogTwice(0);
  var Blocks: TArray<TArray<Byte>>;
  SetLength(Blocks, 10000);
  var Count := 0;
  var Size := 100000;
  while Size > 0 do
    try
      SetLength(Blocks[Count], Size);
      Inc(Count);
    except
      on E: EOutOfMemory do
        Size := Size div 2;
    end;
  var X := LogTwice(5);
  SetLength(Blocks, 0);
  WriteLn('returned ', X);
  LogTwice(0);
end.
