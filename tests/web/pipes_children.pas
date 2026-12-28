program PipesChildren;

// The pipes between the children of a program (docs/spec/web.md 4.12): TStdio.FromChild and
// TStdio.FromStream with the ends of TPipe and of the children. The output is the one of the
// native targets.

uses
  Puy.IO,
  Puy.IO.Pipes,
  Puy.Process,
  Puy.Tasks,
  System.Classes,
  System.SysUtils;

function Child(const Args: array of string): TCommand;
begin
  Result := TCommand.CreateSelf.Args(Args);
end;

// The programs of the children.
procedure RunChild;
begin
  var What := ParamStr(1);
  if What = 'lines' then
    for var I := 1 to StrToInt(ParamStr(2)) do
      WriteLn('line ', I)
  else if What = 'upper' then
    while not Eof do
    begin
      var Line: string;
      ReadLn(Line);
      WriteLn(UpperCase(Line));
    end
  else if What = 'count' then
  begin
    var Lines := 0;
    var Size := 0;
    var InOrder := True;
    while not Eof do
    begin
      var Line: string;
      ReadLn(Line);
      Inc(Lines);
      Inc(Size, Length(Line));
      InOrder := InOrder and SameText(Line, 'line ' + IntToStr(Lines));
    end;
    WriteLn(Lines, ' lines, ', Size, ' characters, in order: ', InOrder);
  end
  else if What = 'first' then
  begin
    var Line: string;
    ReadLn(Line);
    WriteLn('first: ', Line);
  end
  else if What = 'both' then
  begin
    WriteLn('to the output');
    Flush(Output);
    WriteLn(ErrOutput, 'to the error');
  end
  else if What = 'endless' then
    try
      while True do
        WriteLn('more and more');
    except
      on E: EInOutError do
      begin
        // The rest of the output cannot be written either
        WriteLn(ErrOutput, 'endless: ', E.ErrorKind);
        Halt(5);
      end;
    end
  else if What = 'stay' then
  begin
    WriteLn('said');
    Flush(Output);
    Sleep(60000);
  end;
end;

function ReadAll(const Reader: TIOStream): string;
begin
  Result := TStreamReader.Create(Reader).ReadToEnd;
end;

procedure Chains;
begin
  var A := Child(['lines', '3']).Stdout(TStdio.Pipe).Spawn;
  var B := Child(['upper']).Stdin(TStdio.FromChild(A)).Stdout(TStdio.Pipe).Spawn;
  WriteLn(A.Stdout = nil, ' ', B.Stdin = nil);
  Write(Child(['upper']).Stdin(TStdio.FromChild(B)).Output.StdoutText);
  WriteLn(A.Wait.ToString, ', ', B.Wait.ToString);

  // Far more than the pipes hold
  A := Child(['lines', '30000']).Stdout(TStdio.Pipe).Spawn;
  B := Child(['upper']).Stdin(TStdio.FromChild(A)).Stdout(TStdio.Pipe).Spawn;
  WriteLn(Child(['count']).Stdin(TStdio.FromChild(B)).Status.ToString);
  try
    Child(['count']).Stdin(TStdio.FromChild(A)).Spawn;
  except
    on E: EInvalidOperation do
      WriteLn(E.Message);
  end;
end;

procedure Streams;
begin
  // The child gets what the program has not read, and what comes later
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  Writer.WriteText('taken left ');
  var Data: TBytes;
  SetLength(Data, 6);
  Reader.Read(Data, 6);
  WriteLn(TEncoding.UTF8.GetString(Data));
  var Upper := Child(['upper']).Stdin(TStdio.FromStream(Reader)).Stdout(TStdio.Pipe).Spawn;
  Writer.WriteText('and later'#10);
  Writer.Close;
  Write(ReadAll(Upper.Stdout));
  try
    Reader.Read(Data, 1);
  except
    on E: EStreamError do
      WriteLn(E.Message);
  end;

  // So does what comes after a read that was given up
  TPipe.Create(Reader, Writer);
  Reader.ReadTimeout := 20;
  try
    Reader.Read(Data, 1);
  except
    on E: ETimeoutError do
      WriteLn(E.ClassName);
  end;
  Upper := Child(['upper']).Stdin(TStdio.FromStream(Reader)).Stdout(TStdio.Pipe).Spawn;
  Writer.WriteText('not lost'#10);
  Writer.Close;
  Write(ReadAll(Upper.Stdout));

  // The output and the error to one pipe, which ends with the child
  TPipe.Create(Reader, Writer);
  var Both := Child(['both']).Stdout(TStdio.FromStream(Writer)).Stderr(TStdio.ToStdout).Spawn;
  var Said := ReadAll(Reader);
  WriteLn(Pos('to the output', Said) > 0, ' ', Pos('to the error', Said) > 0);
  WriteLn(Both.Wait.ToString);

  // The error alone
  TPipe.Create(Reader, Writer);
  Both := Child(['both']).Stdout(TStdio.Null).Stderr(TStdio.FromStream(Writer)).Spawn;
  Write(ReadAll(Reader));

  // Two children with a pipe of the program, the reader first
  TPipe.Create(Reader, Writer);
  var Count := Child(['count']).Stdin(TStdio.FromStream(Reader)).Spawn;
  Child(['lines', '1000']).Stdout(TStdio.FromStream(Writer)).Status;
  Count.Wait;

  // Into the input of a child that runs already
  Count := Child(['count']).Stdin(TStdio.Pipe).Spawn;
  Child(['lines', '10']).Stdout(TStdio.FromStream(Count.Stdin)).Status;
  Count.Wait;
end;

// What happens when a program at one end is gone.
procedure Ends;
begin
  // The reader: who writes fails
  var Endless := Child(['endless']).Stdout(TStdio.Pipe).Spawn;
  Child(['first']).Stdin(TStdio.FromChild(Endless)).Status;
  WriteLn(Endless.Wait.ToString);

  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  Endless := Child(['endless']).Stdout(TStdio.FromStream(Writer)).Spawn;
  var Data: TBytes;
  SetLength(Data, 4);
  Reader.Read(Data, 4);
  Reader.Close;
  WriteLn(Endless.Wait.ToString);

  // The writer: who reads gets the end after what was written
  var Stays := Child(['stay']).Stdout(TStdio.Pipe).Spawn;
  var Upper := Child(['upper']).Stdin(TStdio.FromChild(Stays)).Stdout(TStdio.Pipe).Spawn;
  Sleep(300);
  Stays.Kill;
  Write(ReadAll(Upper.Stdout));
  WriteLn(Stays.Wait.ToString, ', ', Upper.Wait.ToString);

  // The reader that is killed while it waits for more
  TPipe.Create(Reader, Writer);
  Upper := Child(['upper']).Stdin(TStdio.FromStream(Reader)).Spawn;
  Upper.Kill;
  Upper.Wait;
  try
    // More than is on the way
    while True do
      Writer.WriteText('x');
  except
    on E: EInOutError do
      WriteLn(E.Message);
  end;

  // A child that does not start closes what it was handed
  TPipe.Create(Reader, Writer);
  try
    TCommand.Create('no-such-program').Stdin(TStdio.FromStream(Reader)).Spawn;
  except
    on E: EInOutError do
      WriteLn(E.ErrorKind);
  end;
  try
    Writer.WriteText('x');
  except
    on E: EInOutError do
      WriteLn(E.Message);
  end;
  TPipe.Create(Reader, Writer);
  try
    TCommand.Create('no-such-program').Stdout(TStdio.FromStream(Writer)).Spawn;
  except
    on E: EInOutError do
      WriteLn(E.ErrorKind, ', ', Reader.Read(Data, 4));
  end;
end;

// A child that writes to a pipe nobody reads waits.
procedure Slow;
begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  var Lines := Child(['lines', '100000']).Stdout(TStdio.FromStream(Writer)).Spawn;
  Sleep(1000);
  var Status: TExitStatus;
  WriteLn('ended: ', Lines.TryWait(Status), ' ', Status.Code);
  WriteLn(Length(ReadAll(Reader)));
  WriteLn(Lines.Wait.ToString);
end;

// The program ends while its children write to each other.
procedure Leave;
begin
  var Endless := Child(['endless']).KillOnParentExit(True).Stdout(TStdio.Pipe).Stderr(
    TStdio.Null
  ).Spawn;
  Child(['count']).KillOnParentExit(True).Stdin(TStdio.FromChild(Endless)).Stdout(
    TStdio.Null
  ).Spawn;
  Sleep(100);
  WriteLn('left');
end;

begin
  if ParamCount > 0 then
  begin
    RunChild;
    Exit;
  end;
  Chains;
  Streams;
  Ends;
  Slow;
  Leave;
end.
