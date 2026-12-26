// Says for each script whether official Luau can read and compile it: "path TAB kind TAB line TAB message".
// kind: ok, parse (its parser refuses it) or compile (only its compiler does).
#include "Luau/Allocator.h"
#include "Luau/BytecodeBuilder.h"
#include "Luau/Compiler.h"
#include "Luau/ExperimentalFlags.h"
#include "Luau/ParseOptions.h"
#include "Luau/Parser.h"

#include <chrono>
#include <fstream>
#include <iostream>
#include <sstream>
#include <string>
#include <vector>

static void tell(const std::string& path, const char* kind, int line, std::string message)
{
    for (char& c : message)
        if (c == '\n' || c == '\t' || c == '\r')
            c = ' ';
    std::cout << path << '\t' << kind << '\t' << line << '\t' << message << '\n';
}

int main(int argc, char** argv)
{
    // The language as it is without experiments, like the program `luau` does it.
    for (Luau::FValue<bool>* flag = Luau::FValue<bool>::list; flag; flag = flag->next)
        if (std::string(flag->name).rfind("Luau", 0) == 0 && !Luau::isAnalysisFlagExperimental(flag->name))
            flag->value = true;
    std::vector<std::pair<std::string, std::string>> scripts;
    std::string path;
    while (std::getline(std::cin, path))
    {
        std::ifstream file(path, std::ios::binary);
        std::stringstream text;
        text << file.rdbuf();
        scripts.push_back({path, text.str()});
    }
    // With a number: only how long the reading takes, that many times.
    for (int round = 0; argc > 1 && round < atoi(argv[1]); round++)
    {
        auto start = std::chrono::steady_clock::now();
        size_t broken = 0;
        for (auto& [_, source] : scripts)
        {
            Luau::Allocator allocator;
            Luau::AstNameTable names(allocator);
            broken += !Luau::Parser::parse(source.data(), source.size(), names, allocator).errors.empty();
        }
        std::cout << "official\t" << std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - start).count() << "\t" << broken << "\n";
    }
    if (argc > 1)
        return 0;
    for (auto& [name, source] : scripts)
    {
        Luau::Allocator allocator;
        Luau::AstNameTable names(allocator);
        Luau::ParseResult result = Luau::Parser::parse(source.data(), source.size(), names, allocator);
        if (!result.errors.empty())
        {
            tell(name, "parse", result.errors[0].getLocation().begin.line + 1, result.errors[0].getMessage());
            continue;
        }
        try
        {
            Luau::BytecodeBuilder bytecode;
            Luau::compileOrThrow(bytecode, result, names);
            tell(name, "ok", 0, "");
        }
        catch (Luau::CompileError& error)
        {
            tell(name, "compile", error.getLocation().begin.line + 1, error.what());
        }
    }
}
