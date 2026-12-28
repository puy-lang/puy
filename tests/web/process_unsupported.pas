program ProcessUnsupported;

// What a child of the page cannot have yet (docs/spec/web.md 4.12): each fails with
// ENotSupportedException and starts nothing.

uses
  Puy.IO,
  Puy.IO.Pipes,
  Puy.IO.Poll,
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
    'NewNamespaces',
    procedure
    begin
      TCommand.CreateSelf.Arg('x').NewNamespaces([TNamespace.Pid]).Spawn;
    end
  );
  Fails(
    'Exec',
    procedure
    begin
      TCommand.CreateSelf.Arg('x').Exec;
    end
  );
  // The Pid of a child here is a number of the page, not of the OS
  Fails(
    'Open',
    procedure
    begin
      TProcesses.Open(3);
    end
  );
  Fails(
    'SignalGroup',
    procedure
    begin
      TProcesses.SignalGroup(3, 15);
    end
  );
  // Its pipes work, but not in a TPoll
  Fails(
    'TPoll',
    procedure
    begin
      var Reader: TPipeReader;
      var Writer: TPipeWriter;
      TPipe.Create(Reader, Writer);
      TPoll.Create.Add(Reader, [TPollEvent.Read]);
    end
  );
end.
