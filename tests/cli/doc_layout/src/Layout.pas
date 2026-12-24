unit Layout;

interface

const
  // The fences of the string do not end the block
  Page = '''
    ```text
    x
    ```
    ''';

type
  TCounter = class
    class var
      Total: Integer;
    var
      Value: Integer;
  end;

/// Counts.
///
/// # Parameters
///
/// - `C`: the counter,
/// after an em space.
procedure Count(C: TCounter);

implementation

procedure Count(C: TCounter);
begin
end;

end.
