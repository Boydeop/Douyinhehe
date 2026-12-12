#include <ctranslate2/models/model_reader.h>
#include <ctranslate2/vocabulary.h>
#include <nlohmann/json.hpp>
#include <fstream>
#include <iostream>
int main(int argc,char**argv){
 try {
  ctranslate2::models::ModelFileReader reader(argv[1]);
  ctranslate2::VocabularyInfo info;info.unk_token="<|endoftext|>";info.eos_token="<|endoftext|>";info.bos_token="<|startoftranscript|>";
  auto vocabulary=ctranslate2::models::load_vocabulary(reader,"vocabulary",info);
  if(!vocabulary)throw std::runtime_error("Cannot load the vocabulary from the model directory");
  nlohmann::json tokens=nlohmann::json::array(),roundtrip=nlohmann::json::array();
  for(size_t i=0;i<vocabulary->size();++i){auto token=vocabulary->to_token(i);tokens.push_back(token);roundtrip.push_back(vocabulary->to_id(token));}
  std::cout<<nlohmann::json({{"tokens",tokens},{"roundtrip_ids",roundtrip}}).dump()<<"\n";
 }catch(const std::exception&e){std::cout<<nlohmann::json({{"error",e.what()}}).dump()<<"\n";return 1;}
}
