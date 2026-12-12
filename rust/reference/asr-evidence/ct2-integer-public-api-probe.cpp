#include <ctranslate2/models/whisper.h>
#include <ctranslate2/random.h>
#include <iostream>
#include <future>
#include <vector>
int main() {
  using ctranslate2::StorageView;
  using ctranslate2::models::Whisper;
  using ctranslate2::models::WhisperGenerationResult;
  using ctranslate2::models::WhisperOptions;
  using IntegerGenerate = std::vector<std::future<WhisperGenerationResult>>
    (Whisper::*)(const StorageView&, std::vector<std::vector<size_t>>, WhisperOptions);
  IntegerGenerate volatile integer_generate = static_cast<IntegerGenerate>(&Whisper::generate);
  ctranslate2::set_random_seed(42);
  std::cout << (integer_generate != nullptr ? "public integer-prompt symbol linked" : "missing") << '\n';
}
