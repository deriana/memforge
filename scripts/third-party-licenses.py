"""Prints the licenses of everything that is compiled into the programs.

    python scripts/third-party-licenses.py TARGET PACKAGE...

The release workflow puts the result next to the program, because most of these
licenses require that. It reads what cargo has downloaded and needs no network.
"""

import hashlib
import json
import pathlib
import subprocess
import sys

NAMES = ("license", "licence", "copying", "notice", "unlicense", "copyright")


def compiled(metadata, programs):
    """Ids of the packages that end up in the programs."""
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    names = {package["id"]: package["name"] for package in metadata["packages"]}
    todo = [identity for identity, name in names.items() if name in programs]
    seen = set()
    while todo:
        identity = todo.pop()
        if identity in seen:
            continue
        seen.add(identity)
        for dependency in nodes[identity]["deps"]:
            # Others only run during the build or in tests.
            if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
                todo.append(dependency["pkg"])
    return seen


def texts(package):
    folder = pathlib.Path(package["manifest_path"]).parent
    files = [
        path
        for path in sorted(folder.iterdir())
        if path.is_file() and path.name.lower().startswith(NAMES)
    ]
    # Fonts have licenses of their own.
    files += sorted(folder.glob("fonts/*.txt"))
    return [path.read_text(encoding="utf-8", errors="replace").strip() for path in files]


def main():
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    command += ["--filter-platform", sys.argv[1]]
    metadata = json.loads(subprocess.run(command, check=True, stdout=subprocess.PIPE).stdout)
    ids = compiled(metadata, sys.argv[2:])
    packages = [
        package
        for package in metadata["packages"]
        if package["id"] in ids and package["source"] is not None
    ]
    packages.sort(key=lambda package: (package["name"], package["version"]))

    print("MemForge contains the following packages.\n")
    users = {}
    for package in packages:
        name = f"{package['name']} {package['version']}"
        found = texts(package)
        note = "" if found else ", without a license file in the package"
        print(f"- {name}: {package['license']}, {package['repository']}{note}")
        for text in found:
            digest = hashlib.sha256("".join(text.split()).encode()).digest()
            users.setdefault(digest, (text, []))[1].append(name)
    for text, names in users.values():
        print(f"\n{'=' * 80}\n{', '.join(names)}\n{'=' * 80}\n\n{text}")


if __name__ == "__main__":
    main()
