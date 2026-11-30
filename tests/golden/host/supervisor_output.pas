// puy-test: native-only, test-child, merge-stderr
program SupervisorOutput;

// The children's output: Prefixed writes each line with the name padded to the longest name,
// standard error to standard error; Callback hands over each line with the stream it came from.
// A CR before the LF and a last line without one are lines too, and a line longer than 64 KiB
// is cut before the character that does not fit. A line of exactly 64 KiB whose CR comes before
// its LF arrives is not cut.
uses
  System.SysUtils, System.Generics.Collections, Puy.Process, Puy.Tasks;

function Child(const Name: string; const Command: TCommand; Output: TChildOutput): TSupervisedChild;
begin
  Result := TSupervisedChild.Create(Name, Command);
  Result.Restart := TRestartPolicy.Never;
  Result.StartSeconds := 0;
  Result.Output := Output;
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');

  // One stream is written at a time, so the order of the lines is the child's; the quiet child
  // widens the names.
  var S := TSupervisor.Create;
  S.Add(Child('web', TCommand.Create(ProgramName).Args(['out=hello', 'crlf=dos',
    'tail=no newline']), TChildOutput.Prefixed));
  S.Add(Child('quiet-one', TCommand.Create(ProgramName).Args(['out=hidden', 'err=hidden']),
    TChildOutput.Null));
  S.Run;
  S := TSupervisor.Create;
  S.Add(Child('db', TCommand.Create(ProgramName).Args(['err=oops', 'err=again']),
    TChildOutput.Prefixed));
  S.Add(Child('cache', TCommand.Create(ProgramName).Arg('exit=0'), TChildOutput.Prefixed));
  S.Run;

  var Lines := TList<string>.Create;
  var C := Child('cb', TCommand.Create(ProgramName).Args(['out=one', 'err=two', 'crlf=three',
    'long=65535', 'crsplit=65536', 'tail=end']), TChildOutput.Callback);
  C.OnLine :=
    procedure(Name: string; IsStderr: Boolean; Line: string)
    begin
      if IsStderr then
        WriteLn(Name, ' stderr: ', Line)
      else if Length(Line) > 100 then
        Lines.Add(Name + ' stdout: ' + IntToStr(Length(Line)) + ' characters')
      else
        Lines.Add(Name + ' stdout: ' + Line);
    end;
  S := TSupervisor.Create;
  S.Add(C);
  S.Run;
  for var Line in Lines do
    WriteLn(Line);
  Lines.Free;

  // An exception from OnLine stops the children and comes out of Run.
  C := Child('raises', TCommand.Create(ProgramName).Args(['out=bad', 'sleep=60000']),
    TChildOutput.Callback);
  C.OnLine :=
    procedure(Name: string; IsStderr: Boolean; Line: string)
    begin
      raise EConvertError.Create('rejected ' + Line);
    end;
  S := TSupervisor.Create;
  S.Add(C);
  try
    TTask.WithTimeout(20000, procedure begin S.Run; end);
  except
    on E: Exception do WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn(Ord(S.Status[0].State) = Ord(TChildState.Stopped));
end.
