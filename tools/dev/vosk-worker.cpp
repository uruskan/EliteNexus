// Length-prefixed PCM on stdin. Vosk replies carry JSON text.
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <filesystem>
#include <iostream>
#include <memory>
#include <string>
#include <vector>
#ifdef _WIN32
#define NOMINMAX
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#else
#include <dlfcn.h>
#endif

struct VoskModel;
struct VoskRecognizer;

int main() {
    std::ios::sync_with_stdio(false);
 #ifdef _WIN32
    if (_setmode(_fileno(stdin), _O_BINARY) == -1) return 1;
    const auto path = std::filesystem::absolute(L"libvosk.dll");
    const auto dll = LoadLibraryExW(path.c_str(), nullptr,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    const auto symbol = [dll](const char* name) { return GetProcAddress(dll, name); };
#else
    const auto dll = dlopen("./libvosk.so", RTLD_NOW | RTLD_LOCAL);
    const auto symbol = [dll](const char* name) { return dlsym(dll, name); };
#endif
    if (!dll) return 1;
#define LOAD(name, ...) const auto name = reinterpret_cast<__VA_ARGS__>(symbol("vosk_" #name)); if (!name) return 1
    LOAD(model_new, VoskModel* (*)(const char*));
    LOAD(model_free, void (*)(VoskModel*));
    LOAD(recognizer_new_grm, VoskRecognizer* (*)(VoskModel*, float, const char*));
    LOAD(recognizer_new, VoskRecognizer* (*)(VoskModel*, float));
    LOAD(recognizer_set_words, void (*)(VoskRecognizer*, int));
    LOAD(recognizer_set_partial_words, void (*)(VoskRecognizer*, int));
    LOAD(recognizer_final_result, const char* (*)(VoskRecognizer*));
    LOAD(recognizer_free, void (*)(VoskRecognizer*));
    LOAD(recognizer_accept_waveform_s, int (*)(VoskRecognizer*, const short*, int));
    LOAD(recognizer_result, const char* (*)(VoskRecognizer*));
    LOAD(recognizer_partial_result, const char* (*)(VoskRecognizer*));
    LOAD(set_log_level, void (*)(int));
#undef LOAD
    set_log_level(-1);

    uint32_t sample_rate = 0;
    int verify_single_words = 0;
    if (!(std::cin >> sample_rate >> verify_single_words) || sample_rate < 8000 || sample_rate > 384000) return 2;
    std::string grammar;
    std::getline(std::cin, grammar);
    if (!std::getline(std::cin, grammar) || grammar.empty()) return 2;
    if (grammar.back() == '\r') grammar.pop_back();
    const std::unique_ptr<VoskModel, decltype(model_free)> model(model_new("model"), model_free);
    if (!model) return 1;
    std::unique_ptr<VoskRecognizer, decltype(recognizer_free)>
        rec(recognizer_new_grm(model.get(), static_cast<float>(sample_rate), grammar.c_str()), recognizer_free);
    if (!rec) return 1;
    recognizer_set_words(rec.get(), 1);
    recognizer_set_partial_words(rec.get(), 1);
    // Share the acoustic model and use free dictation to confirm single-word commands.
    std::unique_ptr<VoskRecognizer, decltype(recognizer_free)>
        verifier(verify_single_words ? recognizer_new(model.get(), static_cast<float>(sample_rate)) : nullptr,
                 recognizer_free);
    if (verify_single_words && !verifier) return 1;
    if (verifier) {
        recognizer_set_words(verifier.get(), 1);
        recognizer_set_partial_words(verifier.get(), 1);
    }
    const auto write_json = [](const char* raw) {
        if (!raw) { std::cout << "{}"; return; }
        for (const char* c = raw; *c; ++c) {
            if (*c != '\r' && *c != '\n' && *c != '\t') std::cout.put(*c);
        }
    };
    uint32_t since_partial = 0, utterance = 0;
    std::cout << "ready" << std::endl;

    std::vector<float> input;
    std::vector<short> pcm;
    uint32_t rate = 0, count = 0;
    while (std::cin.read(reinterpret_cast<char*>(&rate), sizeof(rate))) {
        if (!std::cin.read(reinterpret_cast<char*>(&count), sizeof(count))
            || rate != sample_rate || count == 0 || count > 65536) return 2;
        input.resize(count);
        pcm.resize(count);
        if (!std::cin.read(reinterpret_cast<char*>(input.data()), count * sizeof(float))) return 2;
        for (size_t i = 0; i < count; ++i) {
            pcm[i] = std::isfinite(input[i])
                ? static_cast<short>(std::clamp(input[i], -1.0f, 1.0f) * 32767.0f) : 0;
        }
        const int endpoint = recognizer_accept_waveform_s(rec.get(), pcm.data(), count);
        if (endpoint < 0) return 1;
        if (verifier && recognizer_accept_waveform_s(verifier.get(), pcm.data(), count) < 0) return 1;
        since_partial += count;
        // Some microphones never yield a natural endpoint during long background noise.
        // Bound both lattices together. Keep the acoustic model loaded.
        utterance += count;
        if (endpoint || utterance >= rate * 15) {
            utterance = 0;
            std::cout << "J\t";
            write_json(endpoint ? recognizer_result(rec.get()) : recognizer_final_result(rec.get()));
            if (verifier) {
                std::cout << '\t';
                write_json(recognizer_final_result(verifier.get()));
            }
            since_partial = 0;
        } else if (since_partial >= rate / 10) {
            // Word confidence needs lattice alignment. Compute it every 100 ms of input.
            std::cout << "j\t";
            write_json(recognizer_partial_result(rec.get()));
            if (verifier) {
                std::cout << '\t';
                write_json(recognizer_partial_result(verifier.get()));
            }
            since_partial = 0;
        }
        std::cout << std::endl;
        if (!std::cout) return 1;
    }
}
