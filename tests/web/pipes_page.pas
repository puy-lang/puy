program PipesPage;

// The pipes inside the page (docs/spec/web.md 3.12): TPipe.Create with both ends in one program.
// The output is the one of Linux.

uses
  Puy.IO.Pipes,
  Puy.Process,
  Puy.Tasks,
  System.Classes,
  System.SysUtils;

procedure Fails(const What: string; const Run: TProc);
begin
  try
    Run();
    WriteLn(What, ': nothing');
  except
    on E: EInOutError do
      WriteLn(What, ': ', E.ErrorKind, ': ', E.Message);
    on E: Exception do
      WriteLn(What, ': ', E.ClassName, ': ', E.Message);
  end;
end;

// Several writes come in one read, and the end after them.
procedure Ends;
begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  Writer.WriteText('one ');
  Writer.WriteText('two');
  var Data: TBytes;
  SetLength(Data, 100);
  WriteLn('read ', Reader.Read(Data, 2), ', then ', Reader.Read(Data, 100));
  Writer.WriteText('three');
  Writer.Close;
  WriteLn(TStreamReader.Create(Reader).ReadToEnd, '.');
end;

// A writer waits once 64 KiB are not read, until the reader takes them.
procedure Full;
begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  var Data: TBytes;
  SetLength(Data, 65536);
  Writer.Write(Data, Length(Data));
  WriteLn('64 KiB written');
  var Written := False;
  var More := TTask.Future(
    procedure
    begin
      Writer.WriteText('x');
      Written := True;
      Writer.Close;
    end
  );
  Sleep(50);
  WriteLn('one more: ', Written);
  var Total := 0;
  while True do
  begin
    var Got := Reader.Read(Data, Length(Data));
    if Got = 0 then
      Break;
    Inc(Total, Got);
  end;
  More.Wait;
  WriteLn('one more: ', Written, ', read ', Total);
end;

// What each end sees of the other that closed.
procedure Closes;
begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  Writer.WriteText('lost');
  Reader.Close;
  Fails(
    'write',
    procedure
    begin
      Writer.WriteText('x');
    end
  );
  // The writer that waits fails too
  TPipe.Create(Reader, Writer);
  var Waits := TTask.Future(
    procedure
    begin
      Fails(
        'waiting write',
        procedure
        begin
          var Data: TBytes;
          SetLength(Data, 100000);
          Writer.Write(Data, Length(Data));
        end
      );
    end
  );
  Sleep(20);
  Reader.Close;
  Waits.Wait;
  // Another task closes the end that is read
  TPipe.Create(Reader, Writer);
  Waits := TTask.Future(
    procedure
    begin
      Fails(
        'waiting read',
        procedure
        begin
          var Data: TBytes;
          SetLength(Data, 1);
          Reader.Read(Data, 1);
        end
      );
    end
  );
  Sleep(20);
  Reader.Close;
  Waits.Wait;
end;

// A read given up loses nothing; a write given up writes no more.
procedure Deadlines;
begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  Reader.ReadTimeout := 20;
  var Data: TBytes;
  SetLength(Data, 100000);
  Fails(
    'read',
    procedure
    begin
      Reader.Read(Data, 1);
    end
  );
  Writer.WriteText('kept');
  WriteLn('then ', Reader.Read(Data, 100));
  Writer.WriteTimeout := 20;
  try
    Writer.Write(Data, Length(Data));
  except
    on E: ETimeoutError do
      WriteLn(E.ClassName);
  end;
  Writer.Close;
  var Total := 0;
  while True do
  begin
    var Got := Reader.Read(Data, 1000);
    if Got = 0 then
      Break;
    Inc(Total, Got);
  end;
  WriteLn('of the write: ', Total);
end;

// Two tasks that read the same end share what comes.
procedure Shares;
begin
  var Reader: TPipeReader;
  var Writer: TPipeWriter;
  TPipe.Create(Reader, Writer);
  var Total := 0;
  var Read: TProc := procedure
  begin
    var Data: TBytes;
    SetLength(Data, 10);
    while True do
    begin
      var Got := Reader.Read(Data, 10);
      if Got = 0 then
        Break;
      Inc(Total, Got);
    end;
  end;
  var A := TTask.Future(Read);
  var B := TTask.Future(Read);
  for var I := 1 to 5 do
  begin
    Sleep(5);
    Writer.WriteText('12345');
  end;
  Writer.Close;
  A.Wait;
  B.Wait;
  WriteLn('both read ', Total);

  // One takes what the other left
  TPipe.Create(Reader, Writer);
  var Three: TProc := procedure
  begin
    var Data: TBytes;
    SetLength(Data, 3);
    WriteLn('three of six: ', Reader.Read(Data, 3));
  end;
  A := TTask.Future(Three);
  B := TTask.Future(Three);
  Sleep(20);
  Writer.WriteText('abcdef');
  Sleep(100);
  WriteLn('closing');
  Writer.Close;
  A.Wait;
  B.Wait;
end;

begin
  Shares;
  Ends;
  Full;
  Closes;
  Deadlines;
end.
