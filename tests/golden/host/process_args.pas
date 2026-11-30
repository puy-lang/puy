// puy-test: native-only, test-child
program ProcessArgs;

// Argument lists preserve empty, non-ASCII and quoted arguments, without a shell.
uses
  System.Classes, System.SysUtils, Puy.Process;

begin
  var Child := TCommand.Create(GetEnvironmentVariable('PUY_TEST_CHILD'))
    .Arg('args').Args(['plain', 'a b', '', 'q"uote', 'back\slash', 'tail\', 'é日本'])
    .Arg('space tail\').Arg('slash\"quote').Stdout(TStdio.Pipe).Spawn;
  Write(TStreamReader.Create(Child.Stdout).ReadToEnd);
  WriteLn(Child.Wait.Success);
end.
