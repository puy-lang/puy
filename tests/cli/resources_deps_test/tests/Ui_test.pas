// The tests of a package read the files of its dependency packages (docs/spec/packages.md 10.2).
unit Ui_test;

interface

implementation

uses Puy.Resources, Acme.Ui;

[Test]
procedure ReadsTheReplacedPage;
begin
  Assert(Render = 'application page library footer');
  Assert(TResources.ReadAllText('@acme/ui/templates/footer.html') = 'library footer');
end;

end.
