program ProcessUnsupported;

// What a child of the page cannot have yet (docs/spec/web.md 4.12): each fails with
// ENotSupportedException and starts nothing.

uses
  Puy.IO.Pipes,
  Puy.Net.Sockets,
  Puy.Process,
  System.SysUtils;

procedure Fails(const What: string; const Run: TProc);
begin
  try
    Run();
    WriteLn(What, ': nothing');
  except
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

begin
  if ParamCount > 0 then
    Exit;
  Fails(
    'FromFile',
    procedure
    begin
      TCommand.CreateSelf.Arg('x').Stdout(TStdio.FromFile('a.txt')).Spawn;
    end
  );
  Fails(
    'User',
    procedure
    begin
      TCommand.CreateSelf.Arg('x').User('bob').Spawn;
    end
  );
  Fails(
    'TPipe',
    procedure
    begin
      var Reader: TPipeReader;
      var Writer: TPipeWriter;
      TPipe.Create(Reader, Writer);
      Writer.Close;
      Reader.Close;
    end
  );
  Fails(
    'PassListener',
    procedure
    begin
      TCommand.CreateSelf.Arg('x').PassListener(TTcpListener.Listen(0)).Spawn;
    end
  );
end.
