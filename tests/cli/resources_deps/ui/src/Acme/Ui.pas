unit Acme.Ui;

interface

function Render: string;
function Notes: string;

implementation

uses Puy.Resources;

// A name from the root of this package; the application's `overrides/` replaces the page
function Render: string;
begin
  Result := TResources.ReadAllText('templates/page.html') + TResources.ReadAllText('templates/footer.html');
end;

// A file of the path dependency that its `resources` does not name
function Notes: string;
begin
  try
    Result := TResources.ReadAllText('notes.txt');
  except
    on E: Exception do
      Result := E.ClassName + ': ' + E.Message;
  end;
end;

end.
