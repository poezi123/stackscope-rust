#!/usr/bin/env python3
"""Create a local source VSIX using the standard ZIP/XML container format."""
from pathlib import Path
from xml.sax.saxutils import escape, quoteattr
import json, zipfile, sys
root = Path(__file__).resolve().parents[1]
p = json.loads((root/'package.json').read_text())
dest = Path(sys.argv[1]) if len(sys.argv)>1 else root/f"{p['name']}-{p['version']}.vsix"
files = ['package.json','extension.js','render.js','README.md','LICENSE','engine/Cargo.toml','engine/Cargo.lock','engine/src/main.rs','media/stack.css']
manifest = f'''<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011" xmlns:d="http://schemas.microsoft.com/developer/vsx-schema-design/2011">
  <Metadata>
    <Identity Language="en-US" Id={quoteattr(p['name'])} Version={quoteattr(p['version'])} Publisher={quoteattr(p['publisher'])} />
    <DisplayName>{escape(p['displayName'])}</DisplayName>
    <Description xml:space="preserve">{escape(p['description'])}</Description>
    <Tags>{escape(','.join(p['keywords']))}</Tags>
    <Categories>{escape(','.join(p['categories']))}</Categories>
    <Properties><Property Id="Microsoft.VisualStudio.Code.Engine" Value={quoteattr(p['engines']['vscode'])} /><Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="workspace" /></Properties>
    <License>extension/LICENSE</License>
  </Metadata>
  <Installation><InstallationTarget Id="Microsoft.VisualStudio.Code" /></Installation>
  <Dependencies />
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true" />
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true" />
    <Asset Type="Microsoft.VisualStudio.Services.Content.License" Path="extension/LICENSE" Addressable="true" />
  </Assets>
</PackageManifest>'''
content = '''<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="vsixmanifest" ContentType="text/xml" />
  <Default Extension="json" ContentType="application/json" />
  <Default Extension="js" ContentType="application/javascript" />
  <Default Extension="css" ContentType="text/css" />
  <Default Extension="md" ContentType="text/markdown" />
  <Default Extension="toml" ContentType="text/plain" />
  <Default Extension="lock" ContentType="text/plain" />
  <Default Extension="rs" ContentType="text/plain" />
  <Override PartName="/extension/LICENSE" ContentType="text/plain" />
</Types>'''
with zipfile.ZipFile(dest, 'w', compression=zipfile.ZIP_DEFLATED) as z:
    z.writestr('extension.vsixmanifest', manifest)
    z.writestr('[Content_Types].xml', content)
    for f in files:
        z.write(root/f, 'extension/'+f)
print(dest)
