unit Puy.Markdown;

// Markdown (CommonMark 0.31.2 with the GFM extensions) to HTML. The parsing and the rendering are
// in Rust (the crate puy-markdown, through Puy.Markdown.Native). See
// docs/spec/stdlib/Puy.Markdown/README.md.

interface

type
  TMarkdownOptions = record
    // Pass raw HTML through unchanged (never sanitized: only for trusted input)
    AllowRawHtml: Boolean;
    // Keep javascript:, vbscript:, file: and data: URLs of links and images
    AllowUnsafeUrls: Boolean;
    // The GFM extensions; False reads plain CommonMark
    Gfm: Boolean;
    // Write every line ending inside a paragraph as <br />
    HardBreaks: Boolean;
    // The deepest nesting of blocks, and of inlines; 0 or less is the default (64)
    MaxNesting: Integer;
    class function Default: TMarkdownOptions; static;
  end;

  TMarkdown = class sealed
  public
    class function ToHtml(const Source: string): string; overload; static;
    class function ToHtml(const Source: string; const Options: TMarkdownOptions): string;
        overload; static;
  end;

implementation

uses
  Puy.Markdown.Native;

{ TMarkdownOptions }

class function TMarkdownOptions.Default: TMarkdownOptions;
begin
  Result := System.Default(TMarkdownOptions);
  Result.Gfm := True;
end;

{ TMarkdown }

class function TMarkdown.ToHtml(const Source: string): string;
begin
  Result := ToHtml(Source, TMarkdownOptions.Default);
end;

class function TMarkdown.ToHtml(const Source: string; const Options: TMarkdownOptions): string;
begin
  Result := Puy.Markdown.Native.ToHtml(
    Source,
    Options.AllowRawHtml,
    Options.AllowUnsafeUrls,
    Options.Gfm,
    Options.HardBreaks,
    Options.MaxNesting
  );
end;

end.
