program IsolatesBound;

// What is bound to an isolate (docs/spec/isolates.md 12.7, 15): only the main isolate reads
// standard input (EInOutError elsewhere) and changes the working directory (EInvalidOperation
// elsewhere; reading it is fine); a new isolate starts with a copy of its parent's table of
// environment variables as it was at the start, and the two change apart from then on; an
// isolate cannot raise its memory limit above the one it was started with, and the host of the
// runtime refuses to change the limit of the process; an isolate knows its number and name.
// The isolates give their lines back as their results, so that the output has one order.

uses
  System.Classes, System.SysUtils, System.IOUtils, Puy.Console, Puy.OS, Puy.Runtime, Puy.Tasks,
  Puy.Isolates;

function Attempt(const What: string; const Proc: TProc): string;
begin
  try
    Proc();
    Result := What + ': done' + sLineBreak;
  except
    on E: Exception do
      Result := What + ': ' + E.ClassName + ': ' + E.Message + sLineBreak;
  end;
end;

function Named(const Name: string; Limit: Int64): TIsolateOptions;
begin
  Result := Default(TIsolateOptions);
  Result.Name := Name;
  Result.MemoryLimit := Limit;
end;

var
  Line: string;
begin
  WriteLn('main: ', TIsolate.IsMain, ' ', TIsolate.Number, ' [', TIsolate.Name, ']');

  // Standard input and the working directory
  Write(TIsolate.Run<string>(
    function: string
    var
      Buf: TBytes;
    begin
      Result := Attempt('ReadLn',
        procedure begin var S: string; ReadLn(S); if S = '' then Exit end);
      Result := Result + Attempt('Read',
        procedure begin var C: Char; Read(C); if C = ' ' then Exit end);
      Result := Result + Attempt('Eof', procedure begin if Eof then Exit end);
      Result := Result + Attempt('Eoln', procedure begin if Eoln then Exit end);
      SetLength(Buf, 4);
      Result := Result + Attempt('TConsole.Input',
        procedure begin TConsole.Input.Read(Buf, 4) end);
      Result := Result + Attempt('GetCurrentDir', procedure begin GetCurrentDir end);
      Result := Result + Attempt('SetCurrentDir',
        procedure begin SetCurrentDir(GetCurrentDir) end);
      Result := Result + Attempt('TDirectory.SetCurrentDirectory',
        procedure begin TDirectory.SetCurrentDirectory(TDirectory.GetCurrentDirectory) end);
    end).Value);
  ReadLn(Line);
  WriteLn('main read: ', Line);

  // The environment variables: the parent's table at the start
  WriteLn('main has: [', GetEnvironmentVariable('PUY_TEST_HOME'), ']');
  SetEnvironmentVariable('PUY_BOUND', 'before');
  RemoveEnvironmentVariable('PUY_TEST_HOME');
  var Go := TChannel<Boolean>.Create(0);
  var Env := TIsolate.Run<string>(
    function: string
    begin
      Result := GetEnvironmentVariable('PUY_BOUND') + ' [' +
        GetEnvironmentVariable('PUY_TEST_HOME') + ']';
      SetEnvironmentVariable('PUY_BOUND', 'child');
      SetEnvironmentVariable('PUY_CHILD', 'set');
      Go.Receive;
      Result := Result + ' ' + GetEnvironmentVariable('PUY_BOUND');
    end);
  SetEnvironmentVariable('PUY_BOUND', 'after');
  Go.Send(True);
  WriteLn('child saw: ', Env.Value);
  WriteLn('main sees: ', GetEnvironmentVariable('PUY_BOUND'), ' [',
    GetEnvironmentVariable('PUY_CHILD'), ']');

  // The memory limits, the number and the name
  Write(TIsolate.Run<string>(
    function: string
    begin
      Result := IntToStr(TIsolate.Number) + ' [' + TIsolate.Name + '] ' +
        IntToStr(TMemory.IsolateLimit) + sLineBreak;
      Result := Result + Attempt('raise', procedure begin TMemory.SetIsolateLimit(2000000) end);
      Result := Result + Attempt('no limit', procedure begin TMemory.SetIsolateLimit(0) end);
      Result := Result + Attempt('lower', procedure begin TMemory.SetIsolateLimit(500000) end);
      Result := Result + IntToStr(TMemory.IsolateLimit) + sLineBreak;
      Result := Result + Attempt('back', procedure begin TMemory.SetIsolateLimit(1000000) end);
      Result := Result + IntToStr(TMemory.IsolateLimit) + sLineBreak;
    end, Named('worker', 1000000)).Value);
  WriteLn(TIsolate.Run<string>(
    function: string
    begin
      Result := IntToStr(TIsolate.Number) + ' [' + TIsolate.Name + '] ' +
        IntToStr(TMemory.IsolateLimit);
      TMemory.SetIsolateLimit(3000000);
      Result := Result + ' ' + IntToStr(TMemory.IsolateLimit);
    end).Value);
  Write(Attempt('main', procedure begin TMemory.SetIsolateLimit(50000000) end));
  WriteLn(TMemory.IsolateLimit);
  Write(Attempt('main no limit', procedure begin TMemory.SetIsolateLimit(0) end));
  WriteLn(TMemory.IsolateLimit);
  Write(Attempt('negative', procedure begin TMemory.SetIsolateLimit(-1) end));
  Write(Attempt('process', procedure begin TMemory.SetLimit(100000000) end));
  Write(Attempt('process negative', procedure begin TMemory.SetLimit(-5) end));
end.
