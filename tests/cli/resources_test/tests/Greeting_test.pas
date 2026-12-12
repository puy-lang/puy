// The tests of a package read the files of `resources` from the disk (docs/spec/build.md 5.3).
unit Greeting_test;

interface

implementation

uses Puy.Resources;

[Test]
procedure ReadsTheFile;
begin
  Assert(TResources.ReadAllText('data/greeting.txt') = 'hello');
end;

end.
